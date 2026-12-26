// The Storage page: everything OFAST takes on the disk (maps and rounds in Unreal, renders, demos, temporary files),
// by size, and deleting what the user picks, after a confirmation that says what is lost. What it lists, and what
// each deletion removes, is the Rust side's (`storage.rs`): the page only names items.
import { ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  StorageItem,
  StorageKind,
  StorageReport,
  deleteStorage,
  openStorageItem,
  storageReport,
  unrealCaches,
} from "./api";
import { size } from "./names";

/** The parts of the bar, in its order, with their colours (styles.css). */
const PARTS: { kind: StorageKind; label: string }[] = [
  { kind: "map", label: "Maps" },
  { kind: "round", label: "Rounds" },
  { kind: "render", label: "Renders" },
  { kind: "demo", label: "Demos" },
  { kind: "temporary", label: "Temporary files" },
  { kind: "kept", label: "Needed by OFAST" },
];

/** Unreal's own caches, measured once while the Studio is open: they hold a hundred thousand files (20 s). */
let measuredCaches: Promise<StorageItem | null> | undefined;

const sum = (items: StorageItem[]) => items.reduce((bytes, item) => bytes + item.bytes, 0);
const bySize = (a: StorageItem, b: StorageItem) => b.bytes - a.bytes;

export function StoragePage({
  demos,
  busy,
  onBack,
  onDeleted,
}: {
  /** The folder of the demo list. */
  demos: string | null;
  /** A round is being sent or rendered: nothing can be deleted meanwhile. */
  busy: boolean;
  onBack: () => void;
  /** Something was deleted, the items at `paths`: rounds may have left Unreal, demos the list. */
  onDeleted: (paths: string[]) => void;
}) {
  const [report, setReport] = useState<StorageReport | null>(null);
  const [looking, setLooking] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [confirming, setConfirming] = useState(false);
  // What the last deletion did.
  const [done, setDone] = useState<{ freed: number; errors: string[] } | null>(null);

  // Only the latest look is shown, should an earlier one answer after it.
  const look = useRef(0);
  const refresh = useCallback(() => {
    const n = ++look.current;
    setLooking(true);
    storageReport(demos)
      .then(
        (found) => {
          if (n !== look.current) return;
          setReport(found);
          setError(null);
          // What is gone is no longer picked.
          const ids = new Set(found.items.map((item) => item.id));
          setPicked((before) => new Set([...before].filter((id) => ids.has(id))));
        },
        (e) => n === look.current && setError(String(e)),
      )
      .finally(() => n === look.current && setLooking(false));
  }, [demos]);
  useEffect(refresh, [refresh]);

  // Unreal's own caches, once their group is opened; null when there are none.
  const [caches, setCaches] = useState<StorageItem | null | undefined>(undefined);
  const showCaches = () => {
    measuredCaches ??= unrealCaches();
    // Only for information: without them the page misses nothing.
    measuredCaches.then(setCaches, () => setCaches(null));
  };

  const items = report?.items ?? [];
  const of = (kind: StorageKind) => items.filter((item) => item.kind === kind).sort(bySize);
  // A map's rounds are picked with it.
  const isPicked = (item: StorageItem) => picked.has(item.id) || (item.parent !== null && picked.has(item.parent));
  const chosen = items.filter(isPicked);
  const unused = items.filter((item) => item.unused);
  const largest = Math.max(1, ...items.map((item) => item.bytes));

  const pick = (ids: string[], on: boolean) =>
    setPicked((before) => {
      const after = new Set(before);
      for (const id of ids) {
        if (on) after.add(id);
        else after.delete(id);
      }
      return after;
    });

  const row = (item: StorageItem, detail?: ReactNode) => (
    <Row
      key={item.id}
      item={item}
      largest={largest}
      detail={detail}
      picked={isPicked(item)}
      // A round goes with its map: it cannot be left out.
      locked={item.parent !== null && picked.has(item.parent)}
      onPick={(on) => pick([item.id], on)}
      onOpen={() => openStorageItem(item.id).catch((e) => setError(String(e)))}
    />
  );
  const group = (title: string, members: StorageItem[], rows: ReactNode, hint: string, closed = false) =>
    members.length > 0 && (
      <Group
        title={title}
        hint={hint}
        bytes={sum(members)}
        closed={closed}
        picked={members.filter(isPicked).length}
        count={members.length}
        onPick={(on) => pick(members.map((item) => item.id), on)}
      >
        {rows}
      </Group>
    );

  // Each map with its rounds under it, the ones that take the most first; then the rounds whose map is gone.
  const maps = of("map");
  const rounds = of("round");
  const families = maps
    .map((map) => ({ map, rounds: rounds.filter((round) => round.parent === map.id) }))
    .sort((a, b) => b.map.bytes + sum(b.rounds) - a.map.bytes - sum(a.rounds));
  const alone = rounds.filter((round) => !maps.some((map) => map.id === round.parent));
  const [renders, demoFiles, temporary, kept] = [of("render"), of("demo"), of("temporary"), of("kept")];

  return (
    <div className="storage-page">
      <div className="demo-head">
        <button onClick={onBack}>← Demos</button>
        <h2>Storage</h2>
        <span className="muted">{looking && report ? "Looking again…" : ""}</span>
        <button className="storage-refresh" onClick={refresh} disabled={looking}>
          Look again
        </button>
      </div>
      {error && <p className="error">{error}</p>}
      {done && <Outcome done={done} onClose={() => setDone(null)} />}
      {!report && looking && <section className="panel muted">Measuring what takes space (a few seconds)…</section>}
      {report && (
        <>
          <Overview report={report} />
          {unused.length > 0 && (
            <section className="panel storage-unused">
              <span>
                <b>{size(sum(unused))}</b> can go without losing anything: rounds that no longer play and files OFAST
                makes again.
              </span>
              <button onClick={() => pick(unused.map((item) => item.id), true)}>Select them</button>
            </section>
          )}
          <div className="storage-groups">
            {group(
              "Maps and rounds in Unreal",
              [...maps, ...rounds],
              <>
                {families.map(({ map, rounds }) => (
                  <div key={map.id} className="storage-family">
                    {row(map)}
                    {rounds.map((round) => row(round, <RoundState round={round} />))}
                  </div>
                ))}
                {alone.map((round) => row(round, <RoundState round={round} />))}
              </>,
              "A map holds one round at a time: the last one sent",
            )}
            {group("Renders", renders, renders.map((item) => row(item)), "Your videos and images, in Videos\\OFAST")}
            {group(
              "Temporary files",
              temporary,
              temporary.map((item) => row(item)),
              "Made again when they are needed",
            )}
            {group("Demos", demoFiles, demoFiles.map((item) => row(item)), demos ?? "", true)}
            <Group
              title="Not deleted here"
              hint="What OFAST needs, and Unreal's own caches"
              bytes={sum(kept)}
              closed
              onOpen={showCaches}
            >
              {kept.map((item) => row(item))}
              {caches && row(caches)}
              {caches === undefined && <div className="storage-row muted">Measuring Unreal's own caches…</div>}
            </Group>
          </div>
          <div className="storage-actions">
            <span>
              {chosen.length === 0 ? (
                <span className="muted">Tick what you want to delete.</span>
              ) : (
                <>
                  <b>{chosen.length}</b> selected, <b>{size(sum(chosen))}</b>
                </>
              )}
            </span>
            {busy && <span className="muted">A round is being sent or rendered: wait for it to finish to delete.</span>}
            {chosen.length > 0 && <button onClick={() => setPicked(new Set())}>Clear</button>}
            <button
              className="danger"
              disabled={chosen.length === 0 || busy || looking}
              onClick={() => setConfirming(true)}
            >
              Delete…
            </button>
          </div>
        </>
      )}
      {confirming && (
        <Confirm
          chosen={chosen}
          work={() => deleteStorage(chosen.map((item) => item.id), demos)}
          onClose={() => setConfirming(false)}
          onDone={(result) => {
            setConfirming(false);
            setPicked(new Set());
            setDone(result);
            onDeleted(chosen.map((item) => item.path));
            refresh();
          }}
        />
      )}
    </div>
  );
}

/** How much there is in all, the disks, and the share of each part. */
function Overview({ report }: { report: StorageReport }) {
  const parts = PARTS.map((part) => ({
    ...part,
    bytes: sum(report.items.filter((item) => item.kind === part.kind)),
  })).filter((part) => part.bytes > 0);
  const total = parts.reduce((bytes, part) => bytes + part.bytes, 0);
  const share = (bytes: number) => `${Math.max(1, Math.round((100 * bytes) / total))} %`;
  // The part under the mouse: the others fade.
  const [over, setOver] = useState<StorageKind | null>(null);
  const hover = (kind: StorageKind) => ({
    onMouseEnter: () => setOver(kind),
    onMouseLeave: () => setOver(null),
    className: over && over !== kind ? "faded" : undefined,
  });
  return (
    <section className="panel storage-overview">
      <div className="storage-total">
        <span className="storage-figure">{size(total)}</span>
        <span className="muted">
          {report.disks.map((disk) => `${disk.name} ${size(disk.free)} free of ${size(disk.total)}`).join(" · ")}
        </span>
      </div>
      <div
        className="storage-bar"
        role="img"
        aria-label={parts.map((part) => `${part.label}: ${size(part.bytes)}, ${share(part.bytes)}`).join("; ")}
      >
        {parts.map((part) => (
          <div key={part.kind} {...hover(part.kind)} style={{ flexGrow: part.bytes }}>
            <span
              className={`storage-part ${part.kind}`}
              title={`${part.label}: ${size(part.bytes)}, ${share(part.bytes)}`}
            />
          </div>
        ))}
      </div>
      <ul className="storage-legend">
        {parts.map((part) => (
          <li key={part.kind} {...hover(part.kind)}>
            <span className={`storage-key ${part.kind}`} />
            {part.label} <b>{size(part.bytes)}</b> <span className="muted">{share(part.bytes)}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A foldable group of rows, with a box that picks them all when they can be deleted. */
function Group({
  title,
  hint,
  bytes,
  closed,
  picked,
  count,
  onPick,
  onOpen,
  children,
}: {
  title: string;
  hint: string;
  bytes: number;
  closed: boolean;
  /** How many of its `count` members are picked; without `onPick`, none can be. */
  picked?: number;
  count?: number;
  onPick?: (on: boolean) => void;
  /** The user unfolds it. */
  onOpen?: () => void;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(!closed);
  const all = count !== undefined && picked === count;
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (box.current) box.current.indeterminate = !all && (picked ?? 0) > 0;
  }, [all, picked]);
  return (
    <section className="panel storage-group">
      <div className="storage-group-head">
        {onPick ? (
          <input
            ref={box}
            type="checkbox"
            checked={all}
            aria-label={`All of ${title}`}
            onChange={(e) => onPick(e.target.checked)}
          />
        ) : (
          <span />
        )}
        <button
          className="storage-fold"
          aria-expanded={open}
          onClick={() => {
            if (!open) onOpen?.();
            setOpen(!open);
          }}
        >
          <span className="storage-arrow">{open ? "▾" : "▸"}</span>
          <h3>{title}</h3>
          {count !== undefined && <span className="muted">{count}</span>}
          <span className="muted storage-hint">{hint}</span>
        </button>
        <b className="num">{size(bytes)}</b>
      </div>
      {open && children}
    </section>
  );
}

/** Whether a round still plays in Unreal, and why not. */
function RoundState({ round }: { round: StorageItem }) {
  if (!round.replaced) return <span className="badge plays">plays</span>;
  return (
    <>
      <span className="badge">no longer plays</span>{" "}
      <span className="muted">
        {round.parent ? "another round was sent on this map since" : "its map is no longer in Unreal"}
      </span>
    </>
  );
}

function Row({
  item,
  detail,
  largest,
  picked,
  locked,
  onPick,
  onOpen,
}: {
  item: StorageItem;
  detail?: ReactNode;
  /** The largest item's bytes: the full length of the row's bar. */
  largest: number;
  picked: boolean;
  locked: boolean;
  onPick: (on: boolean) => void;
  onOpen: () => void;
}) {
  const deletable = item.kind !== "kept" && item.kind !== "elsewhere";
  return (
    <div className={`storage-row ${item.kind}${picked ? " picked" : ""}`}>
      {deletable ? (
        <input
          type="checkbox"
          checked={picked}
          disabled={locked}
          title={locked ? "It goes with its map" : undefined}
          aria-label={item.name}
          onChange={(e) => onPick(e.target.checked)}
        />
      ) : (
        <span />
      )}
      <div className="storage-name" title={item.path}>
        <div>
          {item.name} {detail}
        </div>
        {item.note && <div className="muted storage-note">{item.note}</div>}
        {item.used_by.length > 0 && <div className="storage-warning">Used by your own {item.used_by.join(", ")}</div>}
      </div>
      <span className="muted">{item.modified ? new Date(item.modified * 1000).toLocaleDateString() : ""}</span>
      <div className="storage-track">
        {item.kind !== "elsewhere" && (
          <span className={`storage-part ${item.kind}`} style={{ width: `${(100 * item.bytes) / largest}%` }} />
        )}
      </div>
      <span className="num">{size(item.bytes)}</span>
      <button className="link" onClick={onOpen} title={`Show in Explorer: ${item.path}`}>
        Open folder
      </button>
    </div>
  );
}

/** What the last deletion did. */
function Outcome({ done, onClose }: { done: { freed: number; errors: string[] }; onClose: () => void }) {
  const SHOWN = 3;
  return (
    <section className={`panel storage-outcome ${done.errors.length > 0 ? "failed" : "done"}`}>
      <div>
        <b>{size(done.freed)} freed.</b>
        {done.errors.length > 0 && (
          <>
            {" "}
            <span className="error">Some files could not be deleted:</span>
            <ul>
              {done.errors.slice(0, SHOWN).map((e) => (
                <li key={e}>{e}</li>
              ))}
              {done.errors.length > SHOWN && <li>and {done.errors.length - SHOWN} more</li>}
            </ul>
          </>
        )}
      </div>
      <button onClick={onClose} title="Close">
        ×
      </button>
    </section>
  );
}

/** What deleting items of a kind costs the user, said before they confirm. */
const LOSSES: { kind: StorageKind; title: (n: number) => string; loss: string }[] = [
  {
    kind: "map",
    title: (n) => (n === 1 ? "1 map" : `${n} maps`),
    loss: "The next round sent on it imports it again: several minutes. Your look for it is kept.",
  },
  {
    kind: "round",
    title: (n) => (n === 1 ? "1 round in Unreal" : `${n} rounds in Unreal`),
    loss: "To open or render it, send it again. What you changed by hand in its sequence is lost; its cinematic cameras are kept.",
  },
  {
    kind: "render",
    title: (n) => (n === 1 ? "1 render" : `${n} renders`),
    loss: "Your videos and images: they can only be rendered again, from the round in Unreal.",
  },
  {
    kind: "demo",
    title: (n) => (n === 1 ? "1 demo" : `${n} demos`),
    loss: "CS2 may no longer offer it for download. Its rounds already in Unreal stay.",
  },
  {
    kind: "temporary",
    title: () => "Temporary files",
    loss: "OFAST and Unreal make them again when they need them.",
  },
];

/** Asks before deleting, and deletes. */
function Confirm({
  chosen,
  work,
  onClose,
  onDone,
}: {
  chosen: StorageItem[];
  work: () => Promise<{ freed: number; errors: string[] }>;
  onClose: () => void;
  onDone: (result: { freed: number; errors: string[] }) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A real modal: Escape closes it, the page behind takes no clicks.
  useEffect(() => dialog.current?.showModal(), []);
  const parts = useMemo(
    () =>
      LOSSES.map((part) => ({ ...part, items: chosen.filter((item) => item.kind === part.kind).sort(bySize) })).filter(
        (part) => part.items.length > 0,
      ),
    [chosen],
  );
  const theirs = [...new Set(chosen.flatMap((item) => item.used_by))];
  const start = () => {
    setDeleting(true);
    setError(null);
    work().then(onDone, (e) => {
      setDeleting(false);
      setError(String(e));
    });
  };
  return (
    <dialog
      ref={dialog}
      className="confirm"
      aria-labelledby="confirm-title"
      onCancel={(e) => {
        e.preventDefault();
        if (!deleting) onClose();
      }}
    >
      <h3 id="confirm-title">Delete {size(sum(chosen))} for good?</h3>
      <div className="confirm-parts">
        {parts.map(({ kind, title, loss, items }) => (
          <div key={kind}>
            <div className="confirm-part">
              <span className={`storage-key ${kind}`} />
              <b>{title(items.length)}</b>
              <span className="num">{size(sum(items))}</span>
            </div>
            <div className="muted">{loss}</div>
            <ul>
              {items.map((item) => (
                <li key={item.id}>
                  {item.name} <span className="muted">{size(item.bytes)}</span>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
      {theirs.length > 0 && (
        <p className="storage-warning">Your own assets use some of it and will miss it: {theirs.join(", ")}</p>
      )}
      <p>It does not go to the Recycle Bin: this cannot be undone.</p>
      {error && <p className="error">{error}</p>}
      <div className="confirm-actions">
        <button autoFocus onClick={onClose} disabled={deleting}>
          Cancel
        </button>
        <button className="danger" onClick={start} disabled={deleting}>
          {deleting ? "Deleting…" : `Delete ${size(sum(chosen))}`}
        </button>
      </div>
    </dialog>
  );
}
