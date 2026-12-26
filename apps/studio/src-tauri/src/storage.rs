//! The Storage page: what OFAST takes on the disk, item by item, and deleting what the user picks.
//!
//! What it lists ([`Kind`]), and where it is:
//!
//! | Items | Where |
//! |---|---|
//! | maps | OFAST's Unreal project: `Content/OFAST/<map>` and its levels in `Content/OFAST/Maps` |
//! | rounds | the project: the sequence `Content/OFAST/Replays/<demo>_r<round>`, the round's folders in `Agents`, `Smokes`, `Effects`, and the shared textures (`Replays/Textures`) no other round uses |
//! | renders | `Videos\OFAST`, a folder a render |
//! | demos | the folder the Studio lists (CS2's replays) |
//! | temporary files | the Studio's exports and cache, Unreal's logs and backups, what deleted rounds left |
//! | kept | the rest of the project and the Studio's window: listed for the sum, not deletable |
//! | elsewhere | Unreal's own caches, shared by all of the user's projects: listed, not deletable ([`unreal_caches`]) |
//!
//! **Which files are a round's.** `import_demo.py` names a round's folders after the last 12 characters of the demo's
//! name (Windows' path limit), so two demos can share them: their rounds are then one item, deleted together. The
//! textures are shared by every round, so they are only deleted with the last round that uses them. That is read
//! from the Unreal packages themselves, without Unreal: a package's header names every package it uses
//! (`package_names`).
//!
//! **Which rounds still play.** A level holds one round, the last one sent: the sequence of an older one is bound to
//! actors that are gone (`render_round.py`, `missing_cut_cameras`). The level's package names the folders of the
//! round it holds, so the others are told apart ([`Item::replaced`]) and can go without losing anything that plays.
//!
//! **Safety.** The UI names items, never paths: each deletion looks at the disk again and only removes files it
//! found itself, inside the folders above (`Places::holds`). It waits for no job: it is refused while a round is
//! sent or rendered, and while Unreal has the project open (`project_open`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::commands::{blocking, demo_files, display, modified, unreal_side};
use crate::unreal::{
    BUSY, IMPORTED, LOOKS, REPLAYS, Sending, disk_space, explore, level_file, level_name,
    renders_dir,
};

/// What an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A map imported into Unreal, with its levels.
    Map,
    /// A round in Unreal.
    Round,
    /// A render in the user's Videos folder.
    Render,
    /// A demo file.
    Demo,
    /// Files OFAST or Unreal make again when they need them.
    Temporary,
    /// OFAST's too, but needed: not deletable here.
    Kept,
    /// Not only OFAST's: shown, not counted, not deletable here.
    Elsewhere,
}

/// One line of the Storage page.
#[derive(Debug, Clone, Serialize)]
pub struct Item {
    /// Names the item to [`delete_storage`] and [`open_storage_item`].
    pub id: String,
    /// What it is.
    pub kind: Kind,
    /// Its name: a map's, `<demo>, round 12`, a file's.
    pub name: String,
    /// What it is for, for the items whose name does not say (temporary, kept, elsewhere).
    pub note: String,
    /// Where it is (its main file or folder).
    pub path: String,
    /// What deleting it frees.
    pub bytes: u64,
    /// When it was last written, seconds since 1970 (0 if unknown).
    pub modified: u64,
    /// The item it goes with: a round's map (deleting the map deletes its rounds, which need its level).
    pub parent: Option<String>,
    /// A round whose level holds another round now, or no longer exists: it neither plays nor renders until it is
    /// sent again.
    pub replaced: bool,
    /// Nothing is lost by deleting it: the page offers to pick these at once.
    pub unused: bool,
    /// The user's own Unreal assets that use it (`/Game/…`): they would miss it.
    pub used_by: Vec<String>,
}

impl Item {
    fn new(kind: Kind, id: impl Into<String>, name: impl Into<String>, path: &Path) -> Self {
        Item {
            id: id.into(),
            kind,
            name: name.into(),
            note: String::new(),
            path: display(path),
            bytes: 0,
            modified: std::fs::metadata(path).map_or(0, |m| modified(&m)),
            parent: None,
            replaced: false,
            unused: false,
            used_by: Vec::new(),
        }
    }

    fn note(mut self, note: &str) -> Self {
        self.note = note.to_owned();
        self
    }
}

/// A disk the items are on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Disk {
    /// Its letter: `C:`.
    pub name: String,
    /// Free bytes.
    pub free: u64,
    /// Its size.
    pub total: u64,
}

/// The Storage page's content.
#[derive(Debug, Serialize)]
pub struct Report {
    /// Everything found, in no particular order.
    pub items: Vec<Item>,
    /// The disks it is on.
    pub disks: Vec<Disk>,
}

/// What a deletion did.
#[derive(Debug, Default, Serialize)]
pub struct Deleted {
    /// Bytes freed.
    pub freed: u64,
    /// What could not be deleted, and why.
    pub errors: Vec<String>,
}

/// The items listed last, by id, for [`open_storage_item`].
#[derive(Debug, Default)]
pub struct Listed(Mutex<HashMap<String, PathBuf>>);

impl Listed {
    fn add(&self, items: &[Item]) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.extend(
            items
                .iter()
                .map(|item| (item.id.clone(), PathBuf::from(&item.path))),
        );
        Ok(())
    }
}

/// What takes space: see the [module docs](self). `demos` is the folder whose demos the Studio lists.
#[tauri::command]
pub async fn storage_report(
    demos: Option<String>,
    app: AppHandle,
    listed: tauri::State<'_, Listed>,
) -> Result<Report, String> {
    let report = blocking(move || {
        let places = Places::of(&app, demos)?;
        let items = survey(&places).items;
        Ok::<_, String>(Report {
            items,
            disks: places.disks(),
        })
    })
    .await??;
    listed.add(&report.items)?;
    Ok(report)
}

/// Unreal's own caches (`%LOCALAPPDATA%\UnrealEngine\Common`), for all of the user's projects: the shaders and
/// textures it prepared. Shown because they are big, never deleted: other projects use them. Apart from
/// [`storage_report`], which would wait for it: they can hold a hundred thousand files (18 s one after the other).
/// `None` without any.
#[tauri::command]
pub async fn unreal_caches(listed: tauri::State<'_, Listed>) -> Result<Option<Item>, String> {
    let item = blocking(|| {
        let common = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("UnrealEngine")
            .join("Common");
        // Their folders, several at a time.
        let parts: Vec<PathBuf> = ["DerivedDataCache", "Zen"]
            .iter()
            .flat_map(|cache| children(&common.join(cache)))
            .collect();
        let mut item = Item::new(
            Kind::Elsewhere,
            "elsewhere:unreal",
            "Unreal's own caches",
            &common,
        )
        .note(
            "Shaders and textures Unreal prepared, for all your Unreal projects and not only OFAST's: the Studio \
             leaves them alone.",
        );
        item.bytes = each(&parts, |part| measure(part)).iter().sum();
        Some(item).filter(|item| item.bytes > 0)
    })
    .await?;
    listed.add(item.as_slice())?;
    Ok(item)
}

/// Deletes the items `ids` for good (not to the Recycle Bin, which would keep their space), and a map's rounds with
/// it. An item that is gone already is no error. `demos` as in [`storage_report`].
#[tauri::command]
pub async fn delete_storage(
    ids: Vec<String>,
    demos: Option<String>,
    app: AppHandle,
    sending: tauri::State<'_, Sending>,
) -> Result<Deleted, String> {
    let _only = sending.0.try_lock().map_err(|_| BUSY.to_owned())?;
    blocking(move || {
        let places = Places::of(&app, demos)?;
        delete(&places, &ids.into_iter().collect())
    })
    .await?
}

/// Shows an item of the last [`storage_report`] in Windows' Explorer: its folder, or the one its file is in.
#[tauri::command]
pub async fn open_storage_item(id: String, listed: tauri::State<'_, Listed>) -> Result<(), String> {
    let path = listed
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .get(&id)
        .cloned()
        .ok_or("This is no longer in the list: look again.")?;
    blocking(move || {
        let folder = if path.is_dir() {
            Some(path.as_path())
        } else {
            path.parent().filter(|p| p.is_dir())
        };
        explore(folder.ok_or("It is no longer there.")?)
    })
    .await?
}

/// The folders OFAST writes to, or lists.
#[derive(Debug, Default)]
struct Places {
    /// OFAST's Unreal project.
    project: Option<PathBuf>,
    /// The Studio's own folder (`%LOCALAPPDATA%\com.ofast.studio`): exports, cache, window.
    data: Option<PathBuf>,
    /// The renders' folder.
    renders: Option<PathBuf>,
    /// The demos' folder.
    demos: Option<PathBuf>,
}

impl Places {
    /// This computer's.
    fn of(app: &AppHandle, demos: Option<String>) -> Result<Self, String> {
        Ok(Places {
            project: unreal_side().map(|side| side.dir().to_owned()),
            data: Some(app.path().app_local_data_dir().map_err(|e| e.to_string())?),
            renders: renders_dir(app).ok(),
            demos: demos.map(PathBuf::from),
        })
    }

    /// Whether `path` is inside one of the folders OFAST deletes in (never one of those folders itself).
    fn holds(&self, path: &Path) -> bool {
        // A path that climbs (`..`) is not where it seems to be.
        let climbs = path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir));
        !climbs
            && [&self.project, &self.data, &self.renders, &self.demos]
                .into_iter()
                .flatten()
                .any(|root| path != root && path.starts_with(root))
    }

    /// The disks of these folders.
    fn disks(&self) -> Vec<Disk> {
        let mut disks: Vec<Disk> = Vec::new();
        for place in [&self.project, &self.data, &self.renders, &self.demos]
            .into_iter()
            .flatten()
        {
            let Some(std::path::Component::Prefix(prefix)) = place.components().next() else {
                continue;
            };
            let name = prefix.as_os_str().to_string_lossy().into_owned();
            // The renders' folder is only made by the first render: the disk is asked through a folder that exists.
            let existing = place.ancestors().find(|p| p.is_dir());
            if !disks.iter().any(|d| d.name == name)
                && let Some((free, total)) = existing.and_then(disk_space)
            {
                disks.push(Disk { name, free, total });
            }
        }
        disks
    }
}

/// What uses a shared texture.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    /// A round, by its key ([`round_key`]).
    Round(String),
    /// Folders of rounds whose sequence is gone.
    Leftover,
    /// Anything else in the project.
    Other,
}

/// A texture of `Replays/Textures`.
#[derive(Debug)]
struct Texture {
    path: PathBuf,
    bytes: u64,
    users: BTreeSet<Owner>,
}

/// Everything found, and what deleting each item removes.
#[derive(Debug, Default)]
struct Survey {
    items: Vec<Item>,
    /// Each item's files and folders, in the order they are deleted: first what makes OFAST take the item for
    /// there (a sequence, a map's import mark), so that a deletion cut short leaves no round or map that looks whole.
    files: HashMap<String, Vec<PathBuf>>,
    /// The rounds' shared textures; none when a package could not be read (what it uses is then unknown).
    textures: Vec<Texture>,
}

impl Survey {
    fn add(&mut self, item: Item, files: Vec<PathBuf>) {
        self.files.insert(item.id.clone(), files);
        self.items.push(item);
    }
}

/// The ids of the items that are not named after a file.
const LEFTOVERS: &str = "temporary:leftovers";
const EXPORTS: &str = "temporary:exports";
const CACHE: &str = "temporary:cache";
const WORK_FILES: &str = "temporary:unreal";
const BACKUPS: &str = "temporary:backups";

fn round_id(key: &str) -> String {
    format!("round:{key}")
}

fn map_id(map: &str) -> String {
    format!("map:{map}")
}

/// Looks at everything in `places`.
fn survey(places: &Places) -> Survey {
    let mut survey = Survey::default();
    if let Some(project) = places.project.as_deref().filter(|p| p.is_dir()) {
        survey_project(project, &mut survey);
    }
    if let Some(data) = &places.data {
        survey_studio(data, &mut survey);
    }
    if let Some(renders) = &places.renders {
        survey_renders(renders, &mut survey);
    }
    if let Some(demos) = &places.demos {
        survey_demos(demos, &mut survey);
    }
    survey
}

/// The Studio's folder: exports left on the way to Unreal, what it remembers of demos, and its window's files.
fn survey_studio(data: &Path, survey: &mut Survey) {
    let exports = data.join("exports");
    let mut item = Item::new(
        Kind::Temporary,
        EXPORTS,
        "Exports on their way to Unreal",
        &exports,
    )
    .note(
        "Textures, players and maps made from CS2's files to send a round. Unreal has its own copy: OFAST makes \
         them again when it needs them.",
    );
    item.bytes = measure(&exports);
    item.unused = true;
    if item.bytes > 0 {
        // The folders inside, not `exports` itself.
        survey.add(item, children(&exports));
    }

    let cache = [data.join("summaries"), data.join("radar")];
    let mut item = Item::new(Kind::Temporary, CACHE, "Demos already read", data)
        .note("Rounds, kills and radar images the Studio remembers: without them a demo takes a few seconds to open again.");
    item.bytes = cache.iter().map(|p| measure(p)).sum();
    if item.bytes > 0 {
        survey.add(item, cache.to_vec());
    }

    let window = data.join("EBWebView");
    let mut item = Item::new(Kind::Kept, "kept:window", "The Studio's window", &window)
        .note("Used while the Studio is open.");
    item.bytes = measure(&window);
    if item.bytes > 0 {
        survey.items.push(item);
    }
}

/// The renders, one by one.
fn survey_renders(renders: &Path, survey: &mut Survey) {
    let found = children(renders);
    let sizes = each(&found, |path| measure(path));
    for (path, bytes) in found.into_iter().zip(sizes) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let mut item = Item::new(Kind::Render, format!("render:{name}"), name, &path);
        item.bytes = bytes;
        survey.add(item, vec![path]);
    }
}

/// The demos of the folder the Studio lists, each with the match info CS2 keeps beside it (`<demo>.dem.info`).
fn survey_demos(folder: &Path, survey: &mut Survey) {
    let Ok(demos) = demo_files(&folder.to_string_lossy()) else {
        return;
    };
    for (path, meta) in demos {
        let (Some(file), Some(name)) = (
            path.file_name().and_then(|n| n.to_str()),
            path.file_stem().and_then(|n| n.to_str()),
        ) else {
            continue;
        };
        let mut item = Item::new(Kind::Demo, format!("demo:{file}"), name, &path);
        let info = path.with_file_name(format!("{file}.info"));
        item.bytes = meta.len() + measure(&info);
        survey.add(item, vec![path.clone(), info]);
    }
}

/// A round in the project, from its files.
#[derive(Debug, Default)]
struct RoundFiles {
    /// "<demo>, round 12"; two when the demos' names end alike.
    names: Vec<String>,
    sequences: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    /// The levels its sequence was built in.
    levels: BTreeSet<String>,
    used_by: BTreeSet<String>,
}

/// OFAST's Unreal project: its maps, its rounds, what deleted rounds left, Unreal's own files in it, and the rest.
fn survey_project(project: &Path, survey: &mut Survey) {
    let content = project.join("Content");
    let ofast = content.join("OFAST");
    let replays = project.join(REPLAYS);
    let shared = replays.join("Textures");

    // The maps: `import_map.py` puts a map's meshes in `OFAST/<map>/<map>`.
    let maps: Vec<String> = folders(&ofast)
        .into_iter()
        .filter(|name| {
            ofast.join(name).join(name).is_dir()
                || LOOKS
                    .iter()
                    .any(|look| project.join(level_file(&level_name(name, look))).is_file())
        })
        .collect();
    let map_of_level: HashMap<String, &String> = maps
        .iter()
        .flat_map(|map| LOOKS.iter().map(move |look| (level_name(map, look), map)))
        .collect();

    // The rounds: their sequences, then the folders named after them.
    let mut rounds: BTreeMap<String, RoundFiles> = BTreeMap::new();
    let mut round_of_sequence: HashMap<String, String> = HashMap::new();
    for path in children(&replays) {
        if let Some(stem) = asset_stem(&path)
            && let Some((demo, number)) = sequence_round(stem)
        {
            let key = round_key(demo, number);
            round_of_sequence.insert(stem.to_owned(), key.clone());
            let round = rounds.entry(key).or_default();
            round.names.push(format!("{demo}, round {number}"));
            round.sequences.push(path);
        }
    }
    let mut leftovers: Vec<PathBuf> = Vec::new();
    // By "<Agents, Smokes…>/<folder>".
    let mut owners: HashMap<String, Owner> = HashMap::new();
    for part in folders(&replays) {
        if part == "Textures" {
            continue;
        }
        for name in folders(&replays.join(&part)) {
            let path = replays.join(&part).join(&name);
            let owner = match folder_round(&part, &name, rounds.keys()) {
                FolderRound::Of(key) => {
                    let key = key.to_owned();
                    if let Some(round) = rounds.get_mut(&key) {
                        round.folders.push(path);
                    }
                    Owner::Round(key)
                }
                FolderRound::Gone => {
                    leftovers.push(path);
                    Owner::Leftover
                }
                FolderRound::NotARound => continue,
            };
            owners.insert(format!("{part}/{name}"), owner);
        }
    }

    // What each package outside the maps uses.
    let skipped: HashSet<PathBuf> = maps
        .iter()
        .map(|map| ofast.join(map))
        .chain([shared.clone()])
        .collect();
    let mut packages = Vec::new();
    find_packages(&content, &skipped, &mut packages);
    let names = each(&packages, |path| package_names(path));
    let complete = names.iter().all(Option::is_some);

    let mut textures: Vec<Texture> = children(&shared)
        .into_iter()
        .filter(|p| asset_stem(p).is_some())
        .map(|path| Texture {
            bytes: measure(&path),
            path,
            users: BTreeSet::new(),
        })
        .collect();
    let mut texture_named: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, texture) in textures.iter().enumerate() {
        let stem = asset_stem(&texture.path).unwrap_or_default();
        for name in [Some(stem), without_number(stem)].into_iter().flatten() {
            texture_named.entry(name.to_owned()).or_default().push(i);
        }
    }

    // The rounds each level holds.
    let mut held: HashMap<String, BTreeSet<Owner>> = HashMap::new();
    let mut maps_used_by: HashMap<&String, BTreeSet<String>> = HashMap::new();
    for (path, names) in packages.iter().zip(&names) {
        let Some(names) = names else { continue };
        let owner = owner_of(path, &replays, &owners, &round_of_sequence);
        let level = path
            .starts_with(ofast.join("Maps"))
            .then(|| path.file_stem()?.to_str())
            .flatten();
        if let Some(level) = level {
            held.entry(level.to_owned()).or_default();
        }
        // The user's own assets: not a round's, nor a level OFAST made, nor its render settings.
        let theirs = (owner == Owner::Other
            && !level.is_some_and(|level| map_of_level.contains_key(level))
            && !path.starts_with(ofast.join("Render")))
        .then(|| game_path(&content, path));
        for name in names {
            let Some(name) = name.strip_prefix("/Game/OFAST/") else {
                continue;
            };
            if let Some(texture) = name.strip_prefix("Replays/Textures/") {
                for &i in texture_named.get(texture).into_iter().flatten() {
                    textures[i].users.insert(owner.clone());
                }
            } else if let Some(used) = name.strip_prefix("Replays/") {
                let used = match used.match_indices('/').nth(1) {
                    // "Agents/<folder>/<asset>"
                    Some((end, _)) => owners.get(&used[..end]).cloned(),
                    None => round_of_sequence.get(used).cloned().map(Owner::Round),
                };
                if let Some(used) = used {
                    if let (Some(theirs), Owner::Round(key)) = (&theirs, &used)
                        && let Some(round) = rounds.get_mut(key)
                    {
                        round.used_by.insert(theirs.clone());
                    }
                    if let Some(level) = level {
                        held.entry(level.to_owned()).or_default().insert(used);
                    }
                }
            } else if let Some(used) = name.strip_prefix("Maps/") {
                if let Owner::Round(key) = &owner
                    && let Some(round) = rounds.get_mut(key)
                {
                    round.levels.insert(used.to_owned());
                }
                if let (Some(theirs), Some(map)) = (&theirs, map_of_level.get(used)) {
                    maps_used_by.entry(map).or_default().insert(theirs.clone());
                }
            } else if let (Some(theirs), Some((map, _))) = (&theirs, name.split_once('/'))
                && let Some(map) = maps.iter().find(|m| *m == map)
            {
                maps_used_by.entry(map).or_default().insert(theirs.clone());
            }
        }
    }

    // Everything listed below, so the rest can be measured without it.
    let mut counted: HashSet<PathBuf> = HashSet::from([shared]);

    let sizes = each(&maps, |map| measure(&ofast.join(map)));
    for (map, bytes) in maps.iter().zip(sizes) {
        let folder = ofast.join(map);
        let mut item = Item::new(Kind::Map, map_id(map), map, &folder);
        item.bytes = bytes;
        item.used_by = maps_used_by
            .remove(map)
            .unwrap_or_default()
            .into_iter()
            .collect();
        let mut files = Vec::new();
        for level in LOOKS.iter().map(|look| level_name(map, look)) {
            files.push(project.join(IMPORTED).join(&level));
            let file = project.join(level_file(&level));
            files.push(file.with_file_name(format!("{level}_BuiltData.uasset")));
            if let Ok(meta) = std::fs::metadata(&file) {
                item.modified = item.modified.max(modified(&meta));
            }
            files.push(file);
        }
        item.bytes += files.iter().map(|f| measure(f)).sum::<u64>();
        files.push(folder);
        counted.extend(files.iter().cloned());
        // Empty folders: a map deleted while a program held one of them.
        if item.bytes > 0 {
            survey.add(item, files);
        }
    }

    for (key, round) in &rounds {
        let owner = Owner::Round(key.clone());
        let mut item = Item::new(
            Kind::Round,
            round_id(key),
            round.names.join(" and "),
            &round.sequences[0],
        );
        item.parent = round
            .levels
            .iter()
            .find_map(|level| map_of_level.get(level))
            .map(|map| map_id(map));
        item.replaced = complete && is_replaced(round, &owner, &held);
        item.used_by = round.used_by.iter().cloned().collect();
        item.unused = item.replaced && item.used_by.is_empty();
        let own = |t: &&Texture| t.users.len() == 1 && t.users.contains(&owner);
        let files: Vec<PathBuf> = round
            .sequences
            .iter()
            .chain(&round.folders)
            .cloned()
            .collect();
        item.bytes = each(&files, |f| measure(f)).iter().sum::<u64>()
            + textures
                .iter()
                .filter(own)
                .map(|t| t.bytes)
                .filter(|_| complete)
                .sum::<u64>();
        counted.extend(files.iter().cloned());
        survey.add(item, files);
    }

    let mut unused = leftovers;
    counted.extend(unused.iter().cloned());
    if complete {
        unused.extend(
            textures
                .iter()
                .filter(|t| t.users.iter().all(|u| *u == Owner::Leftover))
                .map(|t| t.path.clone()),
        );
    }
    let mut item = Item::new(
        Kind::Temporary,
        LEFTOVERS,
        "What deleted rounds left",
        &replays,
    )
    .note("Players, effects and textures in the Unreal project that no round uses any more.");
    item.bytes = each(&unused, |f| measure(f)).iter().sum();
    item.unused = true;
    if item.bytes > 0 {
        survey.add(item, unused);
    }

    let mut item = Item::new(
        Kind::Kept,
        "kept:textures",
        "Textures several rounds share",
        &replays.join("Textures"),
    )
    .note("Weapons, skins and gloves: each goes with the last round that uses it.");
    item.bytes = textures
        .iter()
        .filter(|t| !complete || t.users.len() > 1 || t.users.contains(&Owner::Other))
        .map(|t| t.bytes)
        .sum();
    if item.bytes > 0 {
        survey.items.push(item);
    }
    if complete {
        survey.textures = textures;
    }

    let saved = project.join("Saved");
    let work: Vec<PathBuf> = ["Logs", "Crashes", "ShaderDebugInfo"]
        .iter()
        .map(|name| saved.join(name))
        .chain([
            project.join("DerivedDataCache"),
            project.join(r"Intermediate\CachedAssetRegistry"),
            project.join(r"Intermediate\CachedAssetRegistryDiscovery.bin"),
        ])
        .collect();
    let mut item = Item::new(
        Kind::Temporary,
        WORK_FILES,
        "Unreal's logs and lists",
        project,
    )
    .note(
        "Its logs, crash reports and list of the project's files: Unreal writes them again when it opens the project.",
    );
    item.bytes = work.iter().map(|p| measure(p)).sum();
    item.unused = true;
    counted.extend(work.iter().cloned());
    if item.bytes > 0 {
        survey.add(item, work);
    }

    let backups = saved.join("Autosaves");
    let mut item = Item::new(
        Kind::Temporary,
        BACKUPS,
        "Unreal's automatic backups",
        &backups,
    )
    .note("Copies Unreal makes of what you change in the editor, to get it back after a crash.");
    item.bytes = measure(&backups);
    counted.insert(backups.clone());
    if item.bytes > 0 {
        survey.add(item, vec![backups]);
    }

    let mut item = Item::new(
        Kind::Kept,
        "kept:project",
        "The Unreal project itself",
        project,
    )
    .note(
        "Its settings, your looks and cinematic cameras, and the materials and effects every round uses.",
    );
    item.bytes = measure_without(project, &counted);
    if item.bytes > 0 {
        survey.items.push(item);
    }
}

/// Whether `round` no longer plays: none of its levels holds it (`held`: the rounds of each level there is). What
/// is not known counts as playing: a sequence that names no level, or a round sent without players (it has nothing to
/// find in the level) on a level that holds no other.
fn is_replaced(round: &RoundFiles, owner: &Owner, held: &HashMap<String, BTreeSet<Owner>>) -> bool {
    !round.levels.is_empty()
        && round.levels.iter().all(|level| match held.get(level) {
            Some(rounds) => {
                !rounds.contains(owner) && !(round.folders.is_empty() && rounds.is_empty())
            }
            // Its level is gone.
            None => true,
        })
}

/// Deletes the items `ids` of `places` ([`delete_storage`]).
fn delete(places: &Places, ids: &HashSet<String>) -> Result<Deleted, String> {
    let survey = survey(places);
    // A map's rounds go with it: they need its level.
    let chosen: Vec<&Item> = survey
        .items
        .iter()
        .filter(|item| {
            survey.files.contains_key(&item.id)
                && (ids.contains(&item.id)
                    || item.parent.as_ref().is_some_and(|map| ids.contains(map)))
        })
        .collect();
    let files = |item: &Item| survey.files.get(&item.id).into_iter().flatten();
    if let Some(project) = &places.project
        && chosen
            .iter()
            .any(|item| files(item).any(|f| f.starts_with(project)))
        && project_open(project)
    {
        return Err(
            "OFAST's project is open in Unreal: close Unreal first, it uses these files.".into(),
        );
    }

    let mut remover = Remover::default();
    let mut remove = |path: &Path| {
        if places.holds(path) {
            remover.remove(path);
        } else {
            let error = format!("{}: not one of OFAST's files", display(path));
            remover.deleted.errors.push(error);
        }
    };
    // The rounds first: a map deleted before them would leave rounds that look whole.
    for item in chosen.iter().filter(|i| i.kind == Kind::Round) {
        files(item).for_each(|f| remove(f));
    }
    let gone: BTreeSet<Owner> = chosen
        .iter()
        .filter_map(|item| match item.kind {
            Kind::Round => item.id.strip_prefix("round:"),
            _ => None,
        })
        .map(|key| Owner::Round(key.to_owned()))
        .chain(
            chosen
                .iter()
                .any(|item| item.id == LEFTOVERS)
                .then_some(Owner::Leftover),
        )
        .collect();
    for texture in &survey.textures {
        // Used only by what goes. A texture nothing uses goes with the leftovers, when they are picked.
        if !texture.users.is_empty() && texture.users.is_subset(&gone) {
            remove(&texture.path);
        }
    }
    for item in chosen.iter().filter(|i| i.kind != Kind::Round) {
        files(item).for_each(|f| remove(f));
    }
    Ok(remover.deleted)
}

/// Whether Unreal has the project open: it keeps its log open for itself, so that nobody else can write to it
/// (`FILE_SHARE_READ`) until it closes. Unlike looking for `UnrealEditor.exe`, another project being open does not
/// count. Opening the log for writing changes nothing in it.
fn project_open(project: &Path) -> bool {
    /// `ERROR_SHARING_VIOLATION`.
    const IN_USE: i32 = 32;
    children(&project.join("Saved").join("Logs"))
        .iter()
        .filter(|path| path.extension().is_some_and(|x| x == "log"))
        .any(|path| {
            std::fs::OpenOptions::new()
                .write(true)
                .open(path)
                .is_err_and(|e| e.raw_os_error() == Some(IN_USE))
        })
}

/// Deletes files and folders one by one, going on past those that do not go: a file another program holds must not
/// keep the gigabytes beside it (`std::fs::remove_dir_all` stops there).
#[derive(Debug)]
struct Remover {
    deleted: Deleted,
    /// How many more times it waits for a file to be let go, in all: an antivirus or the search index holds one for
    /// an instant, but a program can hold thousands.
    patience: u32,
}

impl Default for Remover {
    fn default() -> Self {
        Remover {
            deleted: Deleted::default(),
            patience: 10,
        }
    }
}

impl Remover {
    /// Removes a file, or a folder and all in it; a link is removed, not followed. What is not there is no error.
    fn remove(&mut self, path: &Path) {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return;
        };
        if !meta.is_dir() {
            // A link to a folder is removed as a folder.
            let link = meta.file_type().is_symlink();
            if self.attempt(path, |path| {
                if link && std::fs::remove_dir(path).is_ok() {
                    return Ok(());
                }
                std::fs::remove_file(path)
            }) {
                self.deleted.freed += meta.len();
            }
            return;
        }
        let inside = children(path);
        let failed = self.deleted.errors.len();
        inside.iter().for_each(|child| self.remove(child));
        // What stayed in it was said already.
        if self.deleted.errors.len() == failed {
            self.attempt(path, |path| std::fs::remove_dir(path));
        }
    }

    /// Whether `path` is gone after `work`, tried again while there is patience left; what failed is written down.
    fn attempt(&mut self, path: &Path, work: impl Fn(&Path) -> std::io::Result<()>) -> bool {
        loop {
            match work(path) {
                Ok(()) => return true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
                Err(_) if self.patience > 0 => {
                    self.patience -= 1;
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                Err(e) => {
                    let error = format!("{}: {e}", display(path));
                    self.deleted.errors.push(error);
                    return false;
                }
            }
        }
    }
}

/// The bytes of a file, or of all the files in a folder (links are not followed); 0 for what is not there.
fn measure(path: &Path) -> u64 {
    measure_without(path, &HashSet::new())
}

/// [`measure`] without the files and folders of `skip`.
fn measure_without(path: &Path, skip: &HashSet<PathBuf>) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let mut bytes = 0;
    let mut left = vec![path.to_owned()];
    while let Some(folder) = left.pop() {
        for entry in std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            if !skip.is_empty() && skip.contains(&entry.path()) {
                continue;
            }
            // Windows gives a file's size with the folder's listing: nothing is opened.
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => left.push(entry.path()),
                Ok(meta) => bytes += meta.len(),
                Err(_) => {}
            }
        }
    }
    bytes
}

/// The files and folders in `folder` (none if it is not there), sorted.
fn children(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// The names of the folders in `folder`.
fn folders(folder: &Path) -> Vec<String> {
    children(folder)
        .iter()
        .filter(|p| p.is_dir())
        .filter_map(|p| Some(p.file_name()?.to_str()?.to_owned()))
        .collect()
}

/// `work` done on each of `items`, several at a time, in their order. For work that waits on the disk (and on the
/// antivirus reading along): the headers of 6000 packages take 40 s one by one.
fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(12)
        .min(items.len());
    if threads < 2 {
        return items.iter().map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            return mine;
                        };
                        mine.push((i, work(item)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a worker does not panic"))
            .collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// An asset file's name without `.uasset`.
fn asset_stem(path: &Path) -> Option<&str> {
    path.extension()
        .is_some_and(|x| x == "uasset")
        .then(|| path.file_stem()?.to_str())?
}

/// The demo and round number of a sequence's name, `<demo>_r<round>`.
fn sequence_round(stem: &str) -> Option<(&str, u32)> {
    let (demo, number) = stem.rsplit_once("_r")?;
    let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    (digits && !demo.is_empty()).then_some((demo, number.parse().ok()?))
}

/// What a round's folders are named after: the last 12 characters of the demo's name and the round
/// (`import_demo.py`'s `look_folder`, `smoke_volumes.py`'s `round_folder`).
fn round_key(demo: &str, round: u32) -> String {
    let start = demo.char_indices().rev().nth(11).map_or(0, |(i, _)| i);
    format!("{}_r{round}", &demo[start..])
}

/// Whose a folder of `Replays/<part>` is.
#[derive(Debug, PartialEq, Eq)]
enum FolderRound<'a> {
    /// The round of this key.
    Of(&'a str),
    /// A round whose sequence is not there.
    Gone,
    /// Not named after a round: shared, or the user's.
    NotARound,
}

/// Whose the folder `name` of `Replays/<part>` is, `keys` being the rounds that have a sequence: `Agents` has a
/// folder per file of the round (`<key>_<file>`), the others one per round (`<key>`).
fn folder_round<'a>(
    part: &str,
    name: &str,
    keys: impl Iterator<Item = &'a String>,
) -> FolderRound<'a> {
    let agents = part == "Agents";
    let of = keys
        .filter(|key| match name.strip_prefix(key.as_str()) {
            Some(rest) if agents => rest.starts_with('_'),
            Some(rest) => rest.is_empty(),
            None => false,
        })
        .max_by_key(|key| key.len());
    if let Some(key) = of {
        return FolderRound::Of(key);
    }
    let round = if agents {
        name.match_indices("_r").any(|(at, _)| {
            let rest = &name[at + 2..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            digits > 0 && rest[digits..].starts_with('_')
        })
    } else {
        sequence_round(name).is_some()
    };
    if round {
        FolderRound::Gone
    } else {
        FolderRound::NotARound
    }
}

/// Whose the package at `path` is: a round's (its sequence, or in one of its folders), a leftover, or neither.
fn owner_of(
    path: &Path,
    replays: &Path,
    owners: &HashMap<String, Owner>,
    round_of_sequence: &HashMap<String, String>,
) -> Owner {
    let Ok(inside) = path.strip_prefix(replays) else {
        return Owner::Other;
    };
    let mut parts = inside.iter().filter_map(|p| p.to_str());
    let owner = match (parts.next(), parts.next(), parts.next()) {
        (Some(part), Some(folder), Some(_)) => owners.get(&format!("{part}/{folder}")).cloned(),
        (Some(_), None, None) => asset_stem(path)
            .and_then(|stem| round_of_sequence.get(stem))
            .cloned()
            .map(Owner::Round),
        _ => None,
    };
    owner.unwrap_or(Owner::Other)
}

/// A package's name in Unreal: `/Game/<path in Content, without extension>`.
fn game_path(content: &Path, path: &Path) -> String {
    let inside = path.strip_prefix(content).unwrap_or(path);
    let inside = inside.with_extension("");
    format!("/Game/{}", inside.to_string_lossy().replace('\\', "/"))
}

/// The packages (`.uasset`, `.umap`) in `folder`, but in the folders of `skip`.
fn find_packages(folder: &Path, skip: &HashSet<PathBuf>, found: &mut Vec<PathBuf>) {
    let mut left = vec![folder.to_owned()];
    while let Some(folder) = left.pop() {
        for entry in std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if !skip.contains(&path) {
                    left.push(path);
                }
            } else if path
                .extension()
                .is_some_and(|x| x == "uasset" || x == "umap")
            {
                found.push(path);
            }
        }
    }
}

/// An asset's name as Unreal stores it: a name ending in `_<number>` is kept as the text before and the number apart
/// (`FName`), so a package using `…_png_4181819` names `…_png`. `None` without such an ending. (Unreal keeps some
/// endings whole, `_007`: taken for split here too, which can only make a texture look used.)
fn without_number(name: &str) -> Option<&str> {
    let (text, number) = name.rsplit_once('_')?;
    let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    (digits && !text.is_empty()).then_some(text)
}

/// The packages the Unreal package at `path` names (`/Game/…`, without the object after the dot): those it uses, and
/// its own. `None` if it does not read as a package. Only its header is read, where the editor's packages keep their
/// names as plain text.
fn package_names(path: &Path) -> Option<HashSet<String>> {
    /// The header's length is in the first few kilobytes; most headers end in the first 64.
    const START: usize = 64 * 1024;
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(START);
    file.by_ref()
        .take(START as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    let header = header_length(&bytes)?;
    if header > bytes.len() {
        let rest = header - bytes.len();
        file.take(rest as u64).read_to_end(&mut bytes).ok()?;
        if bytes.len() < header {
            return None;
        }
    }
    Some(names_in(&bytes[..header]))
}

/// A package's header length, from its first bytes (`FPackageFileSummary`, Unreal 4.26 to 5.8): a tag, the versions,
/// then `TotalHeaderSize` after either the package's hash (Unreal 5.6 on) or its custom versions.
fn header_length(start: &[u8]) -> Option<usize> {
    const TAG: u32 = 0x9E2A_83C1;
    /// `EUnrealEngineObjectUE5Version::PACKAGE_SAVED_HASH`: the hash and the length moved before the versions.
    const SAVED_HASH: i32 = 1016;
    let int = |at: usize| {
        let bytes = start.get(at..at + 4)?;
        Some(i32::from_le_bytes(bytes.try_into().ok()?))
    };
    if int(0)? as u32 != TAG {
        return None;
    }
    let format = int(4)?;
    // The tag, the format's version, Unreal 3's and Unreal 4's.
    let mut at = 16;
    let mut version = 0;
    if format <= -8 {
        version = int(at)?;
        at += 4;
    }
    // The licensee's version.
    at += 4;
    if version >= SAVED_HASH {
        at += 20;
    } else {
        // Each a 16-byte id and a version.
        let custom = usize::try_from(int(at)?).ok()?;
        at = at.checked_add(4)?.checked_add(custom.checked_mul(20)?)?;
    }
    usize::try_from(int(at)?).ok().filter(|length| *length > 0)
}

/// The `/Game/…` package names in a header's bytes.
fn names_in(header: &[u8]) -> HashSet<String> {
    const ROOT: &[u8] = b"/Game/";
    let mut names = HashSet::new();
    let mut at = 0;
    while let Some(slash) = header[at..].iter().position(|b| *b == b'/') {
        at += slash;
        if !header[at..].starts_with(ROOT) {
            at += 1;
            continue;
        }
        let length = header[at..]
            .iter()
            .position(|b| !b.is_ascii_graphic() || b"\"'.:,()".contains(b))
            .unwrap_or(header.len() - at);
        // Only graphic ASCII, checked above.
        if let Ok(name) = std::str::from_utf8(&header[at..at + length]) {
            names.insert(name.to_owned());
        }
        at += length;
    }
    names
}

// The project's folders are written with Windows' separators (`REPLAYS`, `IMPORTED`), where the Studio runs.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A package as Unreal 5.8 lays its header out, naming `names`; the last bytes are past the header.
    fn package(names: &[&str]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for int in [0x9E2A_83C1_u32 as i32, -9, 864, 522, 1018, 0] {
            bytes.extend(int.to_le_bytes());
        }
        bytes.extend([7; 20]);
        let text: Vec<u8> = names
            .iter()
            .flat_map(|n| [n.as_bytes(), b"\0\x12\x34"].concat())
            .collect();
        let header = i32::try_from(bytes.len() + 4 + text.len()).unwrap();
        bytes.extend(header.to_le_bytes());
        bytes.extend(text);
        bytes.extend(b"/Game/OFAST/Replays/Textures/past_the_header\0");
        bytes
    }

    /// A project folder of a test's own, deleted when the test ends.
    struct Project(PathBuf);

    impl Project {
        fn new(test: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("ofast-storage-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Project(dir)
        }

        fn places(&self) -> Places {
            Places {
                project: Some(self.0.join("Unreal")),
                data: Some(self.0.join("Studio")),
                renders: Some(self.0.join("Videos")),
                demos: Some(self.0.join("replays")),
            }
        }

        fn file(&self, path: &str, bytes: &[u8]) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        /// An asset of the project (`path` in `Content`) naming `names`.
        fn asset(&self, path: &str, names: &[&str]) {
            self.file(&format!("Unreal/Content/{path}"), &package(names));
        }

        fn has(&self, path: &str) -> bool {
            self.0.join(path).exists()
        }

        fn has_asset(&self, path: &str) -> bool {
            self.has(&format!("Unreal/Content/{path}"))
        }

        /// A map with its level in CS2's look, holding the round of `key`.
        fn map(&self, map: &str, key: &str) {
            self.asset(&format!("OFAST/{map}/{map}/SceneImport_{map}.uasset"), &[]);
            self.file(&format!("Unreal/Saved/OFAST/imported/{map}"), b"2");
            self.asset(
                &format!("OFAST/Maps/{map}.umap"),
                &[&format!("/Game/OFAST/Replays/Agents/{key}_tm_1/Body")],
            );
        }

        /// A round of `demo` in the level of `map`, whose players use `textures`.
        fn round(&self, demo: &str, round: u32, map: &str, textures: &[&str]) {
            let key = round_key(demo, round);
            self.asset(
                &format!("OFAST/Replays/{demo}_r{round}.uasset"),
                &[&format!("/Game/OFAST/Maps/{map}")],
            );
            let names: Vec<String> = textures
                .iter()
                .map(|t| format!("/Game/OFAST/Replays/Textures/{t}"))
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            self.asset(
                &format!("OFAST/Replays/Agents/{key}_tm_1/MI_Gun.uasset"),
                &names,
            );
            self.asset(&format!("OFAST/Replays/Effects/{key}/MI_Flash.uasset"), &[]);
        }

        fn texture(&self, name: &str) {
            self.file(
                &format!("Unreal/Content/OFAST/Replays/Textures/{name}.uasset"),
                &[0; 1000],
            );
        }

        fn delete(&self, ids: &[&str]) -> Deleted {
            let ids = ids.iter().map(|id| (*id).to_owned()).collect();
            delete(&self.places(), &ids).unwrap()
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn item<'a>(survey: &'a Survey, id: &str) -> &'a Item {
        survey
            .items
            .iter()
            .find(|item| item.id == id)
            .unwrap_or_else(|| panic!("no {id} in {:#?}", survey.items))
    }

    #[test]
    fn a_package_s_header_names_what_it_uses() {
        let names = names_in(b"\0/Game/A/B\0/Script/Engine\0'/Game/C/D.D'\0/Game/E");
        let expected = ["/Game/A/B", "/Game/C/D", "/Game/E"];
        assert_eq!(names, expected.map(str::to_owned).into());

        let project = Project::new("header");
        project.file("new.uasset", &package(&["/Game/A"]));
        let read = |name: &str| package_names(&project.0.join(name));
        assert_eq!(read("new.uasset"), Some(["/Game/A".to_owned()].into()));
        // Before Unreal 5.6: no hash, the custom versions instead.
        let mut old = Vec::new();
        for int in [0x9E2A_83C1_u32 as i32, -8, 864, 522, 1009, 0, 1] {
            old.extend(int.to_le_bytes());
        }
        old.extend([7; 20]);
        old.extend(60_i32.to_le_bytes());
        old.extend(b"/Game/B\0");
        assert_eq!(old.len(), 60);
        project.file("old.uasset", &old);
        assert_eq!(read("old.uasset"), Some(["/Game/B".to_owned()].into()));
        // Not a package, or one cut short.
        project.file("text.uasset", b"/Game/A");
        assert_eq!(read("text.uasset"), None);
        project.file("cut.uasset", &package(&["/Game/A"])[..50]);
        assert_eq!(read("cut.uasset"), None);
        // A header longer than the first read.
        let long = "/Game/".to_owned() + &"x".repeat(200_000);
        project.file("long.uasset", &package(&[&long, "/Game/Last"]));
        assert_eq!(
            read("long.uasset"),
            Some([long, "/Game/Last".to_owned()].into())
        );
    }

    #[test]
    fn folders_are_told_apart_by_round() {
        assert_eq!(
            round_key("falcons-vs-1win-m2-anubis", 20),
            "in-m2-anubis_r20"
        );
        assert_eq!(round_key("kick", 1), "kick_r1");
        assert_eq!(
            sequence_round("match730_003_272_r5"),
            Some(("match730_003_272", 5))
        );
        assert_eq!(sequence_round("MPC_Replay"), None);
        assert_eq!(sequence_round("M_Smoke"), None);

        let keys = ["ria-m1-dust2_r1".to_owned(), "ria-m1-dust2_r12".to_owned()];
        let of = |part: &str, name: &str| match folder_round(part, name, keys.iter()) {
            FolderRound::Of(key) => key.to_owned(),
            FolderRound::Gone => "gone".into(),
            FolderRound::NotARound => "not a round".into(),
        };
        assert_eq!(of("Agents", "ria-m1-dust2_r1_tm_1"), "ria-m1-dust2_r1");
        assert_eq!(of("Agents", "ria-m1-dust2_r12_tm_1"), "ria-m1-dust2_r12");
        assert_eq!(of("Agents", "ria-m1-dust2_r17_tm_1"), "gone");
        assert_eq!(of("Agents", "MyStuff"), "not a round");
        assert_eq!(of("Effects", "ria-m1-dust2_r12"), "ria-m1-dust2_r12");
        assert_eq!(of("Effects", "ria-m1-dust2_r2"), "gone");
        assert_eq!(of("Effects", "Decals"), "not a round");
    }

    #[test]
    fn only_the_last_round_sent_on_a_map_plays() {
        let project = Project::new("replaced");
        project.round("aurora-vs-furia-m1-dust2", 1, "de_dust2", &[]);
        project.round("aurora-vs-furia-m1-dust2", 17, "de_dust2", &[]);
        project.round("faze-vs-navi-m2-nuke", 3, "de_nuke", &[]);
        project.map("de_dust2", "ria-m1-dust2_r17");
        let survey = survey(&project.places());
        let last = item(&survey, "round:ria-m1-dust2_r17");
        assert!(!last.replaced && !last.unused);
        assert_eq!(last.parent.as_deref(), Some("map:de_dust2"));
        assert_eq!(last.name, "aurora-vs-furia-m1-dust2, round 17");
        let older = item(&survey, "round:ria-m1-dust2_r1");
        assert!(older.replaced && older.unused);
        // Its map is not in the project any more.
        let alone = item(&survey, "round:navi-m2-nuke_r3");
        assert!(alone.replaced && alone.parent.is_none());
    }

    #[test]
    fn a_round_goes_with_the_textures_only_it_uses() {
        let project = Project::new("textures");
        // As Unreal names them: the numbers they end in are kept apart.
        for name in ["own", "own_png_4181819", "both_png_77", "nobody_png_5"] {
            project.texture(name);
        }
        project.round("one", 1, "de_dust2", &["own", "own_png", "both_png"]);
        project.round("two", 2, "de_dust2", &["both_png"]);
        project.map("de_dust2", "two_r2");
        let before = survey(&project.places());
        assert!(item(&before, "round:one_r1").bytes >= 2000);
        assert!(item(&before, "round:two_r2").bytes < 1000);
        assert_eq!(item(&before, "kept:textures").bytes, 1000);
        assert_eq!(item(&before, LEFTOVERS).bytes, 1000);

        let deleted = project.delete(&["round:one_r1"]);
        assert!(deleted.errors.is_empty(), "{:?}", deleted.errors);
        assert_eq!(deleted.freed, item(&before, "round:one_r1").bytes);
        let texture =
            |name: &str| project.has_asset(&format!("OFAST/Replays/Textures/{name}.uasset"));
        assert!(!texture("own") && !texture("own_png_4181819"));
        assert!(texture("both_png_77"), "the other round uses it");
        assert!(texture("nobody_png_5"), "the leftovers were not picked");
        assert!(!project.has_asset("OFAST/Replays/one_r1.uasset"));
        assert!(!project.has_asset("OFAST/Replays/Agents/one_r1_tm_1"));
        assert!(!project.has_asset("OFAST/Replays/Effects/one_r1"));
        assert!(project.has_asset("OFAST/Replays/Agents/two_r2_tm_1/MI_Gun.uasset"));

        // The shared one is the second round's own now.
        assert!(item(&survey(&project.places()), "round:two_r2").bytes >= 1000);
        project.delete(&["round:two_r2", LEFTOVERS]);
        assert!(!texture("both_png_77") && !texture("nobody_png_5"));
    }

    #[test]
    fn textures_stay_when_a_package_does_not_read() {
        let project = Project::new("unreadable");
        project.texture("own");
        project.round("one", 1, "de_dust2", &["own"]);
        project.map("de_dust2", "two_r2");
        // It may use any of them.
        project.file("Unreal/Content/Mine/Unknown.uasset", b"not a package");
        let found = survey(&project.places());
        let round = item(&found, "round:one_r1");
        assert!(!round.replaced, "not known");
        assert!(found.items.iter().all(|item| item.id != LEFTOVERS));
        project.delete(&["round:one_r1"]);
        assert!(project.has_asset("OFAST/Replays/Textures/own.uasset"));
        assert!(!project.has_asset("OFAST/Replays/one_r1.uasset"));
    }

    #[test]
    fn a_map_goes_with_its_rounds_and_comes_back_when_needed() {
        let project = Project::new("map");
        project.map("de_dust2", "one_r1");
        project.asset("OFAST/Maps/de_dust2_realistic.umap", &[]);
        project.map("de_nuke", "two_r2");
        project.round("one", 1, "de_dust2", &[]);
        project.round("two", 2, "de_nuke", &[]);
        project.file("Unreal/Saved/OFAST/Looks/de_dust2.json", b"{}");
        project.file("Unreal/OFASTSandbox.uproject", b"{}");
        let deleted = project.delete(&["map:de_dust2"]);
        assert!(deleted.errors.is_empty(), "{:?}", deleted.errors);
        for gone in [
            "Unreal/Content/OFAST/de_dust2",
            "Unreal/Content/OFAST/Maps/de_dust2.umap",
            "Unreal/Content/OFAST/Maps/de_dust2_realistic.umap",
            // The Studio imports the map again without it.
            "Unreal/Saved/OFAST/imported/de_dust2",
            "Unreal/Content/OFAST/Replays/one_r1.uasset",
            "Unreal/Content/OFAST/Replays/Agents/one_r1_tm_1",
        ] {
            assert!(!project.has(gone), "{gone} stayed");
        }
        for kept in [
            "Unreal/OFASTSandbox.uproject",
            // The user's look, for when the map comes back.
            "Unreal/Saved/OFAST/Looks/de_dust2.json",
            "Unreal/Saved/OFAST/imported/de_nuke",
            "Unreal/Content/OFAST/de_nuke",
            "Unreal/Content/OFAST/Maps/de_nuke.umap",
            "Unreal/Content/OFAST/Replays/two_r2.uasset",
        ] {
            assert!(project.has(kept), "{kept} went");
        }
    }

    #[test]
    fn demos_whose_names_end_alike_are_one_item() {
        let project = Project::new("alike");
        project.round("aurora-vs-furia-m1-dust2", 4, "de_dust2", &[]);
        project.round("spirit-vs-furia-m1-dust2", 4, "de_dust2", &[]);
        let survey = survey(&project.places());
        assert_eq!(
            item(&survey, "round:ria-m1-dust2_r4").name,
            "aurora-vs-furia-m1-dust2, round 4 and spirit-vs-furia-m1-dust2, round 4"
        );
    }

    #[test]
    fn the_user_s_own_assets_are_pointed_out() {
        let project = Project::new("theirs");
        project.map("de_dust2", "two_r2");
        project.round("one", 1, "de_dust2", &["gun"]);
        project.round("two", 2, "de_dust2", &[]);
        project.texture("gun");
        project.asset("Movie/Final.uasset", &["/Game/OFAST/Replays/one_r1"]);
        project.asset("Movie/Set.umap", &["/Game/OFAST/de_dust2/de_dust2/Wall"]);
        project.asset("Movie/Wall.uasset", &["/Game/OFAST/Replays/Textures/gun"]);
        let survey = survey(&project.places());
        let round = item(&survey, "round:one_r1");
        assert_eq!(round.used_by, ["/Game/Movie/Final"]);
        assert!(round.replaced && !round.unused, "their film uses it");
        assert_eq!(item(&survey, "map:de_dust2").used_by, ["/Game/Movie/Set"]);
        assert!(item(&survey, "round:two_r2").used_by.is_empty());
        project.delete(&["round:one_r1"]);
        assert!(project.has_asset("OFAST/Replays/Textures/gun.uasset"));
    }

    #[test]
    fn renders_demos_and_temporary_files_are_deleted_one_by_one() {
        let project = Project::new("files");
        project.file("Videos/one_720p/0001.png", &[0; 10]);
        project.file("Videos/two_720p/0001.png", &[0; 20]);
        project.file("replays/a.dem", &[0; 30]);
        project.file("replays/a.dem.info", &[0; 5]);
        project.file("replays/b.dem", &[0; 40]);
        project.file("Studio/exports/maps/de_nuke/de_nuke.gltf", &[0; 50]);
        project.file("Studio/exports/demos/textures/gun.png", &[0; 60]);
        project.file("Studio/summaries/1.json", &[0; 7]);
        project.file("Studio/EBWebView/Cookies", &[0; 8]);
        project.file("Unreal/Saved/Logs/OFASTSandbox.log", &[0; 9]);
        project.file("Unreal/Saved/Config/Editor.ini", &[0; 3]);
        let found = survey(&project.places());
        assert_eq!(item(&found, "render:two_720p").bytes, 20);
        assert_eq!(item(&found, "demo:a.dem").bytes, 35);
        assert_eq!(item(&found, EXPORTS).bytes, 110);
        assert_eq!(item(&found, WORK_FILES).bytes, 9);
        assert_eq!(item(&found, "kept:project").bytes, 3);
        let deleted = project.delete(&[
            "render:one_720p",
            "demo:a.dem",
            EXPORTS,
            WORK_FILES,
            // Not deletable, not there, or not OFAST's: nothing happens.
            "kept:window",
            "kept:project",
            "render:gone",
            "render:..",
            "map:..",
        ]);
        assert!(deleted.errors.is_empty(), "{:?}", deleted.errors);
        assert_eq!(deleted.freed, 10 + 35 + 110 + 9);
        for gone in [
            "Videos/one_720p",
            "replays/a.dem",
            "replays/a.dem.info",
            "Studio/exports/maps",
            "Unreal/Saved/Logs",
        ] {
            assert!(!project.has(gone), "{gone} stayed");
        }
        for kept in [
            "Videos/two_720p/0001.png",
            "replays/b.dem",
            "Studio/exports",
            "Studio/summaries/1.json",
            "Studio/EBWebView/Cookies",
            "Unreal/Saved/Config/Editor.ini",
        ] {
            assert!(project.has(kept), "{kept} went");
        }
    }

    #[test]
    fn a_file_in_use_keeps_only_itself() {
        use std::os::windows::fs::OpenOptionsExt;
        let project = Project::new("held");
        for name in ["a", "held", "z"] {
            project.file(&format!("Studio/exports/demos/{name}.png"), &[0; 100]);
        }
        project.file("Studio/exports/maps/de_nuke.gltf", &[0; 100]);
        let held = std::fs::OpenOptions::new()
            .read(true)
            // Shared with nobody.
            .share_mode(0)
            .open(project.0.join("Studio/exports/demos/held.png"))
            .unwrap();
        let deleted = project.delete(&[EXPORTS]);
        assert_eq!(deleted.freed, 300);
        assert_eq!(deleted.errors.len(), 1, "{:?}", deleted.errors);
        assert!(deleted.errors[0].contains("held.png"));
        assert!(!project.has("Studio/exports/maps"));
        assert!(!project.has("Studio/exports/demos/z.png"));
        drop(held);
        let deleted = project.delete(&[EXPORTS]);
        assert_eq!((deleted.freed, deleted.errors.len()), (100, 0));
        assert!(!project.has("Studio/exports/demos"));
    }

    #[test]
    fn a_link_is_deleted_and_what_it_leads_to_stays() {
        let project = Project::new("link");
        project.file("elsewhere/film.mov", &[0; 100]);
        project.file("Videos/one/1.png", &[0; 10]);
        // A junction, which needs no rights (a symbolic link does).
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(project.0.join("Videos").join("one").join("link"))
            .arg(project.0.join("elsewhere"))
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let found = survey(&project.places());
        assert!(item(&found, "render:one").bytes < 100, "not followed");
        let deleted = project.delete(&["render:one"]);
        assert!(deleted.errors.is_empty(), "{:?}", deleted.errors);
        assert!(!project.has("Videos/one"));
        assert!(project.has("elsewhere/film.mov"));
    }

    #[test]
    fn nothing_outside_ofast_s_folders_is_deleted() {
        let project = Project::new("outside");
        let places = project.places();
        let inside = project.0.join("Unreal").join("Content").join("a.uasset");
        assert!(places.holds(&inside));
        // The folders themselves, what is beside them, and paths that climb out.
        assert!(!places.holds(&project.0.join("Unreal")));
        assert!(!places.holds(&project.0.join("Unreal2").join("a")));
        assert!(!places.holds(&project.0));
        assert!(!places.holds(&project.0.join("Videos").join("..").join("a")));
    }

    #[test]
    fn a_project_open_in_unreal_is_left_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let project = Project::new("open");
        project.map("de_nuke", "one_r1");
        project.file("Unreal/Saved/Logs/OFASTSandbox.log", b"log");
        project.file("Videos/one/1.png", b"1");
        // As Unreal opens it: others may read it, not write to it.
        const FILE_SHARE_READ: u32 = 1;
        let log = std::fs::OpenOptions::new()
            .append(true)
            .share_mode(FILE_SHARE_READ)
            .open(project.0.join("Unreal/Saved/Logs/OFASTSandbox.log"))
            .unwrap();
        let picked = |id: &str| delete(&project.places(), &[id.to_owned()].into());
        assert!(picked("map:de_nuke").unwrap_err().contains("close Unreal"));
        assert!(project.has_asset("OFAST/Maps/de_nuke.umap"));
        // What is not in the project can go.
        assert_eq!(picked("render:one").unwrap().freed, 1);
        drop(log);
        assert!(picked("map:de_nuke").unwrap().errors.is_empty());
        assert!(!project.has_asset("OFAST/Maps/de_nuke.umap"));
    }
}
