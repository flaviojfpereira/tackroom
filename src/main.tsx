import { useCallback, useState, useRef, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  AlertCircle,
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronRight,
  Copy,
  Ellipsis,
  FolderOpen,
  FolderSearch,
  GitCompareArrows,
  History,
  LayoutGrid,
  Lock,
  PanelLeft,
  PanelRight,
  Plug,
  Plus,
  RefreshCw,
  Search,
  SquarePen,
  X,
} from 'lucide-react'
import {
  Composer,
  Comparison,
  Difference,
  Modal,
  PlacementEditor,
  frontMatter,
  insert,
  type Placement,
} from './Editor'
import { Home, Saves } from './Home'
import { McpPage } from './Mcp'
import {
  agents,
  basename,
  icons,
  kinds,
  Menu,
  plural,
  Readers,
  short,
  skillName,
  visibleAgents,
  when,
  Worker,
  type Agent,
  type Change,
  type Item,
  type Preview,
  type Profile,
  type Request,
  type Revision,
  type Snapshot,
} from './library'
import catalog from './starters.json'
import './styles.css'

const win = getCurrentWindow(),
  compact = win.label === 'capture'
const starters = catalog.profiles
const nav = {
  overview: LayoutGrid,
  instruction: icons.instruction,
  skill: icons.skill,
  mcp: Plug,
  style: icons.style,
  history: History,
}
const labels = {
  overview: 'Overview',
  ...kinds,
  mcp: 'MCP servers',
  history: 'History',
  compare: 'Differences',
}
type Page = keyof typeof labels
type View = { scope: string; profile: number; page: Page; agent: Agent | null; file: string; query: string }
const first: View = { scope: '', profile: 0, page: 'overview', agent: null, file: '', query: '' }
const toggle = <T,>(arr: T[], val: T) => (arr.includes(val) ? arr.filter((x) => x !== val) : [...arr, val])
const size = (n: number) =>
  n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' KB' : (n / 1048576).toFixed(1) + ' MB'
const sources: Record<string, string> = {
  Initial: 'First seen',
  External: 'Changed in another app',
  Restored: 'Restored',
}
/** Differences to show one by one. A skill that comes or goes as a whole brings its links along. */
function grouped(list: Change[]) {
  const out = new Map<string, { name: string; whole: boolean; off: boolean; list: Change[] }>()
  for (const c of list) {
    const whole = !c.path.endsWith('.md') && (c.before === null || c.after === null)
    const name = basename(c.path)
    const key = whole ? name : c.path
    const off = whole && c.resources.some((r) => r.endsWith('→ Absent'))
    out.set(key, { name, whole, off, list: [...(out.get(key)?.list ?? []), c] })
  }
  return [...out.values()].sort((a, b) => Number(a.whole) - Number(b.whole))
}
/** A name nobody uses yet, also not in the archive. */
function unused(name: string, list: Profile[]) {
  let n = 1
  const next = () => (n === 1 ? name : name + ' ' + n)
  while (list.some((p) => p.name === next())) n++
  return next()
}
const some = (paths: string[]) => (paths.length === 1 ? skillName(paths[0]) : plural(paths.length, 'skill'))
type Toast = { text: string; readers?: Agent[]; undo?: number }

function App() {
  const [view, setView] = useState(first)
  const { scope, profile, page, agent, file, query } = view
  const [back, setBack] = useState<View[]>([]),
    [forward, setForward] = useState<View[]>([])
  const [data, setData] = useState<Snapshot>(),
    [error, setError] = useState(''),
    [toast, setToast] = useState<Toast>()
  const [left, setLeft] = useState(true),
    [right, setRight] = useState(() => localStorage.getItem('details') === 'open')
  useEffect(() => localStorage.setItem('details', right ? 'open' : 'closed'), [right])
  const drag = useRef<{ x: number; y: number; path: string; moving: boolean } | null>(null)
  const [dragging, setDragging] = useState(false)
  const [selected, setSelected] = useState<string[]>([]),
    [revs, setRevs] = useState<Revision[]>([])
  const [tab, setTab] = useState('Text'),
    [focus, setFocus] = useState('')
  const [placement, setPlacement] = useState<Placement>()
  const fileArea = useRef<HTMLTextAreaElement>(null)
  const [form, setForm] = useState<Request>(),
    [review, setReview] = useState<{ req: Request; result: Preview; key: string; generation: number }>()
  const [busy, setBusy] = useState(false),
    [reload, setReload] = useState(0),
    [updated, redraw] = useState(0)
  const [visible, setVisible] = useState(!compact)
  const search = useRef<HTMLInputElement>(null),
    seq = useRef(0),
    scroll = useRef<HTMLElement>(null)
  const [name, setName] = useState(''),
    [style, setStyle] = useState(''),
    [keep, setKeep] = useState(true),
    [includeSecrets, setIncludeSecrets] = useState(false),
    [compareFiles, setCompareFiles] = useState<[string, string] | null>(null)
  const [savedScroll] = useState(new Map<string, number>())
  const refresh = useCallback(async () => {
    const n = ++seq.current
    try {
      const d = await invoke<Snapshot>('snapshot', { scope, profile })
      if (seq.current === n) {
        setData(d)
      }
    } catch (e) {
      if (seq.current === n) setError(String(e))
    }
  }, [scope, profile])
  useEffect(() => {
    if (!visible) return
    void refresh()
    const rescan = () => void refresh()
    const t = setInterval(() => {
      if (!document.hidden) rescan()
    }, 12000)
    const stop = listen('saved', rescan)
    const traySwitch = listen<number>('tray-switch', (ev) => {
      if (compact) return
      void invoke<Snapshot>('snapshot', { scope: '', profile: 0 }).then((fresh) => {
        setData(fresh)
        setView({ ...first })
        void invoke<Preview>('preview', {
          req: { kind: 'switch', scope: '', profile: ev.payload, generation: fresh.workspace.generation },
        }).then((result) =>
          setReview({
            req: { kind: 'switch', scope: '', profile: ev.payload },
            result,
            key: '',
            generation: fresh.workspace.generation,
          }),
        )
      })
    })
    window.addEventListener('focus', rescan)
    return () => {
      ++seq.current
      clearInterval(t)
      window.removeEventListener('focus', rescan)
      void stop.then((f) => f())
      void traySwitch.then((f) => f())
    }
  }, [refresh, visible])
  useEffect(() => {
    if (!compact) return
    const stop = listen('capture-open', () => {
      setVisible(true)
      void refresh()
      setTimeout(() => document.querySelector('textarea')?.focus(), 90)
    })
    void win.isVisible().then(setVisible)
    return () => {
      void stop.then((f) => f())
    }
  }, [refresh])
  useEffect(() => {
    if (!toast) return
    const t = setTimeout(() => setToast(undefined), toast.undo ? 7000 : 3000)
    return () => clearTimeout(t)
  }, [toast])
  const scrollKey = JSON.stringify(view)
  function go(change: Partial<View>, travel = 0) {
    const next = { ...view, ...change }
    if (!travel) {
      setBack([...back.slice(-49), view])
      setForward([])
    } else if (travel < 0) {
      setBack(back.slice(0, -1))
      setForward([...forward, view])
    } else {
      setForward(forward.slice(0, -1))
      setBack([...back, view])
    }
    if (scroll.current) savedScroll.set(scrollKey, scroll.current.scrollTop)
    if (next.scope !== scope || next.profile !== profile) {
      ++seq.current
      setData(undefined)
      setToast(undefined)
    }
    setView(next)
    setTab('Text')
    setFocus('')
    setSelected([])
    setRevs([])
    setError('')
    setForm(undefined)
  }
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = savedScroll.get(scrollKey) ?? 0
  }, [scrollKey, !!data])
  useEffect(() => {
    const area = fileArea.current
    const q = query.trim().toLowerCase()
    const at = area && q ? area.value.toLowerCase().indexOf(q) : -1
    if (!area || at < 0) return
    const ruler = area.cloneNode() as HTMLTextAreaElement
    ruler.value = area.value.slice(0, at)
    ruler.className = 'source ruler'
    area.after(ruler)
    area.focus()
    area.setSelectionRange(at, at + q.length)
    area.scrollTop = ruler.scrollHeight - area.clientHeight / 2
    ruler.remove()
  }, [file, !!data])
  const reset = (s = '', p = 0) => go({ ...first, scope: s, profile: p })
  const capture = () => invoke('show_capture').catch((e) => setError(String(e)))
  async function project() {
    try {
      const dirs = await invoke<string[]>('choose_projects')
      if (dirs.length === 1) reset(dirs[0])
      else if (dirs.length) {
        await refresh()
        setToast({ text: 'Added ' + plural(dirs.length, 'project') })
      }
    } catch (e) {
      setError(String(e))
    }
  }
  const close = () => {
    setVisible(false)
    void win.hide()
  }
  const w = data?.workspace
  const person = w?.profiles.find((p) => p.id === w.selected)
  const draftKey = JSON.stringify([scope, w?.selected, file])
  const typed = localStorage.getItem(draftKey)
  const current = data?.inventory.files[file]
  const base =
    typed === null
      ? (current?.text ?? null)
      : (JSON.parse(localStorage.getItem(draftKey + 'base') ?? 'null') as string | null)
  const text = typed ?? current?.text ?? ''
  const dirty = typed !== null && text !== (base ?? '')
  function discard() {
    localStorage.removeItem(draftKey)
    localStorage.removeItem(draftKey + 'base')
    redraw(updated + 1)
  }
  const ask = (req: Request) =>
    invoke<Preview>('preview', {
      req: { profile: w!.selected, scope, ...req, generation: w!.generation },
    })
  async function attempt(step: () => Promise<void>) {
    if (busy || !w) return
    setBusy(true)
    setError('')
    try {
      await step()
    } catch (e) {
      setError(String(e))
      await refresh()
    } finally {
      setBusy(false)
    }
  }
  const preview = (req: Request, key = '') =>
    attempt(async () => {
      setReview({ req, result: await ask(req), key, generation: w!.generation })
      setName(req.name ?? '')
    })
  /** Saves without a review: for steps that stay inside Tackroom, or take back the last save. */
  const direct = (req: Request) =>
    attempt(async () => {
      setToast(undefined)
      const result = await ask(req)
      if (result.blocked || result.notes.some((n) => n.startsWith('Left out')))
        setReview({ req, result, key: 'direct', generation: w!.generation })
      else await save(req, result, 'direct')
    })
  const confirm = () => attempt(async () => review && save(review.req, review.result, review.key))
  async function save(req: Request, result: Preview, key: string) {
    const undo = await invoke<number>('confirm', { token: result.token })
    if (key === 'compose') {
      localStorage.removeItem(JSON.stringify(['compose', scope, w!.selected, compact]))
      setReload(reload + 1)
    }
    if (key === 'file') discard()
    const place = req.scope ?? scope
    const target = w!.personal.concat(w!.profiles).find((p) => p.id === (req.profile ?? w!.selected))
    setReview(undefined)
    setPlacement(undefined)
    setForm(undefined)
    setSelected([])
    setRevs([])
    setStyle('')
    if (req.kind === 'switch' || (req.kind === 'undo' && key !== 'direct')) {
      reset(scope, req.kind === 'undo' && w!.draft ? w!.selected : 0)
      await refresh()
    } else if (req.kind === 'duplicate') {
      const latest = await invoke<Snapshot>('snapshot', { scope: place, profile: 0 })
      reset(place, latest.workspace.profiles.at(-1)!.id)
    } else await refresh()
    const skills = req.kind.startsWith('skill ') && req.paths!
    setToast({
      text: skills
        ? (req.kind === 'skill off' ? 'Turned off ' : 'Turned on ') + some(skills)
        : req.kind === 'link instruction'
          ? 'Shared with ' + req.agent
          : req.kind === 'mcp off'
            ? 'Turned off ' + req.name
            : req.kind === 'mcp on'
              ? 'Turned on ' + req.name
              : req.kind === 'mcp remove'
                ? 'Removed ' + req.name
                : req.kind.startsWith('mcp ')
                  ? 'Saved ' + req.name
                  : req.kind === 'duplicate'
                    ? 'Created ' + req.name
                    : req.kind === 'switch'
                      ? 'Your tools now use ' + target?.name
                      : req.kind === 'undo'
                        ? 'Undone'
                        : result.draft
                          ? 'Saved in ' + person?.name
                          : 'Saved',
      readers:
        result.draft || req.kind === 'duplicate'
          ? []
          : agents.filter((a) => result.changes.some((c) => c.readers.includes(a))),
      undo: req.kind === 'undo' || place !== scope ? 0 : undo,
    })
    if (compact) setTimeout(close, 900)
  }
  async function manage(req: Request) {
    try {
      await invoke('manage', { req: { scope, profile: w?.selected, generation: w?.generation, ...req } })
      setForm(undefined)
      setError('')
      if (req.kind === 'forget' && req.paths![0] === scope) reset()
      else if (req.kind === 'archive' && req.profile === w?.selected) reset(scope)
      else await refresh()
    } catch (e) {
      setError(String(e))
    }
  }
  function saveFile() {
    if (!current || current.locked || !dirty) return
    void preview(
      {
        kind: 'edit',
        edits: [
          { path: file, before: base, after: base?.includes('\r\n') ? text.replace(/\r?\n/g, '\r\n') : text },
        ],
      },
      'file',
    )
  }
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (review || form || placement) return
      if (e.key === 'Escape') {
        if (compact) close()
        else if (right && innerWidth < 1060) setRight(false)
        else if (file) go({ file: '' })
        else if (query) setView({ ...view, query: '' })
        else if (agent) go({ agent: null })
        else if (page !== 'overview') go({ page: 'overview' })
      }
      if (e.metaKey || e.ctrlKey) {
        if (e.shiftKey && e.code === 'Space') {
          e.preventDefault()
          void capture()
        }
        if ((e.key === 'k' || e.key === 'f') && !compact) {
          e.preventDefault()
          setLeft(true)
          setTimeout(() => search.current?.select(), 20)
        }
        if (e.key === 'n' && !compact) {
          e.preventDefault()
          void capture()
        }
        if (file && (e.key === 'Enter' || e.key === 's')) {
          e.preventDefault()
          saveFile()
        }
      }
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  })
  if (!data || !w)
    return (
      <div className="loading">
        {error || 'Opening Tackroom…'}
        {error && <button onClick={() => reset()}>Open Personal</button>}
      </div>
    )
  const { files, routes, alerts, styles } = data.inventory
  const activeTools = visibleAgents(data)
  const entries = Object.entries(files)
  const prefix = person?.name ?? 'Project files'
  const unsaved = (p: string) => {
    const key = JSON.stringify([scope, w.selected, p]),
      draft = localStorage.getItem(key)
    return draft !== null && draft !== (JSON.parse(localStorage.getItem(key + 'base') ?? 'null') ?? '')
  }
  const display = (p: string) => short(p, data, scope)
  const many = w.profiles.length > (scope ? 0 : 1)
  const live = scope ? 'the project' : w.active_name
  const q = query.toLowerCase().trim()
  const match = (v: Item) => q && (v.text ?? '').split('\n').find((line) => line.toLowerCase().includes(q))
  const onPage = entries.filter(([p, v]) =>
    !q
      ? page === 'overview' || page === v.kind
      : [p, v.name, v.description, v.text, v.warning, ...v.aliases, ...v.readers]
          .join(' ')
          .toLowerCase()
          .includes(q),
  )
  const shown = onPage
    .filter(([, v]) => !agent || v.readers.includes(agent))
    .sort(
      (a, b) =>
        Number(!!b[1].text) - Number(!!a[1].text) ||
        a[1].kind.localeCompare(b[1].kind) ||
        a[1].name.localeCompare(b[1].name),
    )
  const home = page === 'overview' && !agent && !q
  const chosen = file || focus
  const item = files[chosen]
  const skills = entries.filter(([, v]) => v.kind === 'skill')
  const add = (p: string) => setSelected(toggle(selected, p))
  const open = (p: string) => go({ file: p })
  const copy = (paths: string[], target: Agent, p = w.selected) =>
    preview({ kind: 'copy', source: w.selected, paths, agent: target, profile: p })
  const inUse = (p: string, v: Item) =>
    v.kind === 'style' &&
    [v.name, basename(p).replace(/\.md$/, '')].includes(data.inventory.active_style ?? '')
  /** In the profile in use this moves real folders, so it goes through the review. */
  const flip = (kind: 'skill on' | 'skill off', paths: string[]) =>
    void (w.draft ? direct : preview)({ kind, paths })
  const offs = w.off.filter(
    (o) =>
      (!agent || o.readers.includes(agent)) &&
      (q ? (o.name + ' ' + o.description).toLowerCase().includes(q) : page === 'skill'),
  )
  const use = (id: number) => void preview({ kind: 'switch', profile: id, scope: '' })
  const reveal = (path: string) => invoke('reveal', { path }).catch((e) => setError(String(e)))
  const clip = (value: string, done: string) =>
    navigator.clipboard
      .writeText(value)
      .then(() => setToast({ text: done }))
      .catch(() => setError('Select the text and press ⌘C.'))
  function endDrag(e: React.PointerEvent) {
    const from = drag.current
    if (!from || (!from.moving && Math.hypot(e.clientX - from.x, e.clientY - from.y) <= 5)) return
    from.moving = true
    setDragging(false)
    const target = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest<HTMLElement>('[data-agent],[data-profile]')
    if (!target) return
    const id = target.dataset.profile
    void copy(
      selected.includes(from.path) ? selected : [from.path],
      (target.dataset.agent as Agent | undefined) ?? files[from.path].readers[0],
      id ? Number(id) : undefined,
    )
  }
  async function restore(rows: Revision[]) {
    try {
      const edits = await Promise.all(
        rows.map(async (r) => ({
          path: r.path,
          before: files[r.path]?.text ?? null,
          restore: r.id,
          after: await invoke<string | null>('revision', {
            id: r.id,
            scope: w!.draft ? 'draft/' + w!.selected : scope,
            path: r.path,
          }),
        })),
      )
      void preview({ kind: 'restore', edits })
    } catch (e) {
      setError(String(e))
    }
  }
  const differences = grouped(w.changes)
  const err = error && (
    <div role="alert" className="error bar">
      <span>{error}</span>
      <i />
      <button aria-label="Close message" onClick={() => setError('')}>
        <X />
      </button>
    </div>
  )
  const composer = (
    <Composer
      key={JSON.stringify([scope, w.selected, reload])}
      scope={scope}
      compact={compact}
      data={data}
      visible={activeTools}
      showTool={(a) => void manage({ kind: 'show tool', agent: a })}
      named={many}
      disabled={busy || !!w.recovery}
      place={setPlacement}
      review={(req) => preview(req, 'compose')}
    />
  )
  const copyMenu = (paths: string[], label: string, className: string) => (
    <Menu className={className} label={label}>
      {activeTools.map((a) => {
        const has = paths.every((p) => files[p]?.readers.includes(a))
        return (
          <button key={a} disabled={has && !many} onClick={() => copy(paths, a)}>
            <Worker agent={a} />
            {a}
            <i />
            {has && <small>Has it</small>}
          </button>
        )
      })}
    </Menu>
  )
  const undo = (id: number) => void preview({ kind: 'undo', id })
  const newest = new Set<string>()
  const changed = new Set(data.history.map((r) => r.path).filter((p, i, all) => all.indexOf(p) !== i))
  const versions = data.history
    .filter((r) => (file ? r.path === file : changed.has(r.path)))
    .map((r) => {
      const now = !newest.has(r.path)
      newest.add(r.path)
      return (
        <div className="row bar" key={r.id}>
          {!file && now && <span className="gap" />}
          {!file && !now && (
            <input
              type="checkbox"
              aria-label={'Pick ' + basename(r.path) + ' from ' + when(r.time)}
              checked={revs.some((x) => x.id === r.id)}
              onChange={() =>
                setRevs(
                  revs.some((x) => x.id === r.id)
                    ? revs.filter((x) => x.id !== r.id)
                    : [...revs.filter((x) => x.path !== r.path), r],
                )
              }
            />
          )}
          <button className="grow entry" disabled={now} onClick={() => restore([r])}>
            {!file && <b className="cut">{files[r.path]?.name ?? basename(r.path)}</b>}
            <span className={file ? '' : 'muted'}>
              {sources[r.source] ?? 'Saved here'}
              {r.deleted && ' · no file'}
              {many && r.profile && ' · ' + r.profile}
            </span>
            {!file && <small className="cut">{display(r.path)}</small>}
            <i />
            {now && <small className="tag">Current</small>}
            <time title={new Date(r.time * 1000).toLocaleString()}>{when(r.time)}</time>
            {now ? <span className="gap" /> : <ChevronRight />}
          </button>
        </div>
      )
    })
  const history = (
    <>
      <div className="bar">
        <h1>History</h1>
        <i />
        <button className="quiet" onClick={() => setForm({ kind: 'clear history' })}>
          Clear history…
        </button>
      </div>
      {w.groups.length ? (
        <Saves list={w.groups} undo={undo} busy={busy} />
      ) : (
        <p>Nothing saved here yet. Every change you make in Tackroom shows up here, with an Undo.</p>
      )}
      <details hidden={!versions.length}>
        <summary>Older versions of each file · {versions.length - changed.size}</summary>
        {!!revs.length && (
          <div className="bar">
            <button className="primary" onClick={() => restore(revs)}>
              Restore {plural(revs.length, 'file')}…
            </button>
          </div>
        )}
        <div className="rows">{versions}</div>
      </details>
    </>
  )
  const change = w.changes.find((c) => c.path === file || c.path + '/SKILL.md' === file)
  const editor = current && (
    <>
      <div className="bar">
        <button aria-label="Back to the list" onClick={() => go({ file: '' })}>
          <ArrowLeft />
        </button>
        <h1 className="cut">{current.name}</h1>
        <Readers list={current.readers} />
        {inUse(file, current) && <small className="tag">In use</small>}
        <i />
        <button title="Show in Finder" aria-label="Show in Finder" onClick={() => reveal(file)}>
          <FolderSearch />
        </button>
        <button title="Copy text" aria-label="Copy text" onClick={() => clip(text, 'Text copied')}>
          <Copy />
        </button>
        {current.kind === 'skill' ? (
          copyMenu([file], 'Copy to…', 'secondary')
        ) : (
          <Menu className="secondary" label={current.kind === 'style' ? 'Adapt to…' : 'Copy to…'}>
            {agents.map((a) => {
              const path = data.inventory.destinations[a]
              const target = files[path]
              const reason =
                current.readers.includes(a) || path === file
                  ? 'Already reads it'
                  : !target || target.locked
                    ? 'Read-only'
                    : unsaved(path)
                      ? 'Unsaved edits'
                      : ''
              return (
                <button
                  key={a}
                  disabled={!!reason || !text.trim()}
                  onClick={() => {
                    const area = fileArea.current
                    const selection =
                      area && tab === 'Text' ? area.value.slice(area.selectionStart, area.selectionEnd) : ''
                    openCopyInstruction(file, a, selection)
                  }}
                >
                  <Worker agent={a} />
                  {a}
                  <i />
                  {reason && <small>{reason}</small>}
                </button>
              )
            })}
          </Menu>
        )}
        {!current.locked && (
          <button className="primary" disabled={!dirty || busy} onClick={saveFile}>
            Review <kbd>⌘↩</kbd>
          </button>
        )}
      </div>
      <div className="bar tabs">
        {['Text', 'Changes', 'Versions'].map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
        <i />
        {dirty ? (
          <button onClick={discard}>Drop my edits</button>
        ) : (
          <small className="cut" title={file}>
            {display(file)}
          </small>
        )}
      </div>
      {current.locked && (
        <p className="locked">
          <Lock /> <b>Read-only here.</b> {current.locked}
        </p>
      )}
      {dirty && base !== current.text && (
        <div className="note warn">
          This file changed in another app while you were editing. Compare both under Changes.{' '}
          <button
            className="secondary"
            onClick={() => {
              localStorage.setItem(draftKey + 'base', JSON.stringify(current.text))
              redraw(updated + 1)
            }}
          >
            Keep my edits
          </button>
        </div>
      )}
      {current.warning && (
        <p className="note warn">
          <AlertCircle /> {current.warning}
        </p>
      )}
      <textarea
        hidden={tab !== 'Text'}
        spellCheck={false}
        ref={fileArea}
        aria-label="File text"
        className="source"
        value={text}
        readOnly={!!current.locked}
        placeholder="Write an instruction…"
        onChange={(e) => {
          if (typed === null) localStorage.setItem(draftKey + 'base', JSON.stringify(current.text))
          localStorage.setItem(draftKey, e.target.value)
          redraw(updated + 1)
        }}
      />
      {tab === 'Changes' &&
        (dirty ? (
          <Comparison edit={{ path: file, before: current.text, after: text }} />
        ) : change ? (
          <Difference change={change} display={display} />
        ) : (
          <p>No unsaved changes.</p>
        ))}
      {tab === 'Versions' &&
        (versions.length ? <div className="rows">{versions}</div> : <p>No other versions yet.</p>)}
    </>
  )
  const compare = (
    <>
      <div className="bar wrap">
        <h1>{prefix}</h1>
        <small>compared with {live}</small>
        <i />
      </div>
      {w.changes.length ? (
        <div className="bar wrap">
          <button onClick={() => setSelected(selected.length ? [] : w.changes.map((c) => c.path))}>
            {selected.length ? 'Pick none' : 'Pick all'}
          </button>
          <i />
          <button
            className="secondary"
            disabled={!selected.length}
            onClick={() => preview({ kind: 'import', paths: selected })}
          >
            Take from {live}
          </button>
          <button
            className="secondary"
            disabled={!selected.length}
            onClick={() => preview({ kind: 'promote', paths: selected })}
          >
            Copy to {live}
          </button>
        </div>
      ) : (
        <p>No differences. Edit a file here and it shows up.</p>
      )}
      {differences.map(({ name, whole, off, list }) => {
        const paths = list.map((c) => c.path)
        const picked = paths.every((p) => selected.includes(p))
        return (
          <div key={paths[0]}>
            <label>
              <input
                type="checkbox"
                checked={picked}
                onChange={() =>
                  setSelected([...selected.filter((p) => !paths.includes(p)), ...(picked ? [] : paths)])
                }
              />
              {name}
              {whole && <small>{off ? 'Turned off in ' + prefix : 'Only in ' + prefix}</small>}
            </label>
            {!whole && <Difference change={list[0]} display={display} />}
          </div>
        )
      })}
    </>
  )

  const list = (
    <>
      <div className="bar wrap">
        <h1>{q ? 'Results' : page === 'overview' ? agent : labels[page]}</h1>
        <small>
          {plural(shown.length, page === 'skill' && !q ? 'skill' : page === 'style' && !q ? 'style' : 'file')}
        </small>
        <i />
        {page === 'style' && (
          <>
            <small>Switch with /output-style in Claude Code</small>
            <button className="secondary" onClick={() => setForm({ kind: 'style' })}>
              <Plus />
              New style
            </button>
          </>
        )}
        {selected.length > 0 && (
          <>
            <button className="quiet" onClick={() => setSelected([])}>
              Clear
            </button>
            {!scope && (
              <button className="secondary" onClick={() => flip('skill off', selected)}>
                Turn off {selected.length}
              </button>
            )}
            {copyMenu(selected, 'Copy ' + selected.length + ' to…', 'primary')}
          </>
        )}
      </div>
      <div className="filters chips" hidden={page === 'style' && !q}>
        {activeTools.map((a) => (
          <button
            key={a}
            className={'chip c' + agents.indexOf(a)}
            aria-pressed={a === agent}
            data-agent={a}
            onClick={() =>
              q ? setView({ ...view, agent: a === agent ? null : a }) : go({ agent: a === agent ? null : a })
            }
          >
            <Worker agent={a} size={17} />
            {a}
            <small>{onPage.filter(([, v]) => v.readers.includes(a)).length}</small>
            {a === agent && <Check />}
          </button>
        ))}
      </div>
      <div className="rows">
        {shown.map(([p, v], index) => {
          const Icon = icons[v.kind]
          const line = match(v)
          const hit = q && line ? line.toLowerCase().indexOf(q) : -1
          const from = Math.max(0, hit - 30)
          return (
            <div
              key={p}
              className={'row bar ' + (focus === p ? 'on ' : '') + (selected.includes(p) ? 'picked' : '')}
              data-skill={v.kind === 'skill' || undefined}
              onClick={() => setFocus(p)}
            >
              <Icon />
              {v.kind === 'skill' && (
                <input
                  aria-label={'Select ' + v.name}
                  type="checkbox"
                  checked={selected.includes(p)}
                  onChange={() => add(p)}
                />
              )}
              <button
                className="grow entry"
                onFocus={() => setFocus(p)}
                onPointerDown={(e) => {
                  drag.current = null
                  if (v.kind !== 'skill' || e.button !== 0) return
                  drag.current = { x: e.clientX, y: e.clientY, path: p, moving: false }
                  e.currentTarget.setPointerCapture(e.pointerId)
                }}
                onPointerMove={(e) => {
                  const start = drag.current
                  if (
                    start &&
                    e.currentTarget.hasPointerCapture(e.pointerId) &&
                    !start.moving &&
                    Math.hypot(e.clientX - start.x, e.clientY - start.y) > 5
                  ) {
                    start.moving = true
                    setDragging(true)
                  }
                }}
                onPointerUp={endDrag}
                onPointerCancel={() => {
                  drag.current = null
                  setDragging(false)
                }}
                onClick={() => {
                  if (!drag.current?.moving) open(p)
                  drag.current = null
                }}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                    e.preventDefault()
                    const next = index + (e.key === 'ArrowDown' ? 1 : -1)
                    if (next < 0) search.current?.focus()
                    else document.querySelectorAll<HTMLButtonElement>('.entry')[next]?.focus()
                  }
                  if (e.key === ' ') {
                    e.preventDefault()
                    if (v.kind === 'skill') add(p)
                    else setFocus(p)
                  }
                }}
              >
                <b className="cut">{v.name}</b>
                {unsaved(p) && <small className="tag warm">Unsaved</small>}
                {inUse(p, v) && <small className="tag">In use</small>}
                {v.text === null && <small className="tag">Not created yet</small>}
                {hit >= 0 && line ? (
                  <small className="cut hit">
                    {from > 0 && '…'}
                    {line.slice(from, hit)}
                    <mark>{line.slice(hit, hit + q.length)}</mark>
                    {line.slice(hit + q.length)}
                  </small>
                ) : (
                  <small className="cut" title={p}>
                    {v.kind === 'instruction' || !v.description ? display(v.path) : v.description}
                  </small>
                )}
                <i />
                {v.warning && (
                  <span title={v.warning}>
                    <AlertCircle className="warn" />
                  </span>
                )}
                {v.locked && (
                  <span title={'Read-only here. ' + v.locked}>
                    <Lock />
                  </span>
                )}
                <Readers list={v.readers} slots />
                <time>{v.modified ? when(v.modified) : ''}</time>
              </button>
              {v.kind === 'skill' && !scope && (
                <button
                  role="switch"
                  aria-checked
                  aria-label={v.name}
                  title="Turn off"
                  disabled={busy}
                  onClick={(e) => {
                    e.stopPropagation()
                    flip('skill off', [p])
                  }}
                />
              )}
            </div>
          )
        })}
        {!shown.length && !offs.length && (
          <p>
            {q
              ? 'Nothing found for “' + query.trim() + '”.'
              : page === 'skill'
                ? 'No skills here yet. A skill is a folder with a SKILL.md file.'
                : page === 'style'
                  ? 'No output styles yet. They change how Claude Code answers.'
                  : 'Nothing here.'}
          </p>
        )}
      </div>
      {offs.length > 0 && (
        <section className="block">
          <h3>Turned off</h3>
          <div className="rows">
            {offs.map((o) => (
              <div className="row bar off" key={o.id}>
                <icons.skill />
                <span className="bar grow">
                  <b className="cut">{o.name}</b>
                  <small className="cut">{o.description}</small>
                  <i />
                  <Readers list={o.readers} slots />
                  <time />
                </span>
                <button
                  role="switch"
                  aria-checked={false}
                  aria-label={o.name}
                  title="Turn on"
                  disabled={busy}
                  onClick={() => flip('skill on', [o.id])}
                />
              </div>
            ))}
          </div>
        </section>
      )}
    </>
  )
  const inspector = (
    <aside className="inspector">
      <div className="bar">
        <h2>Details</h2>
        <i />
        <button aria-label="Close details" onClick={() => setRight(false)}>
          <X />
        </button>
      </div>
      {item ? (
        <>
          <div>
            <b>{item.name}</b>
            {item.description && <p>{item.description}</p>}
          </div>
          <div>
            <h3>Location</h3>
            <code title={chosen}>{display(chosen)}</code>
            <div className="bar wrap">
              <button className="secondary" onClick={() => reveal(chosen)}>
                Show in Finder
              </button>
              <button className="secondary" onClick={() => clip(chosen, 'Path copied')}>
                Copy path
              </button>
            </div>
          </div>
          <div>
            <h3>Read by</h3>
            {item.readers.map((a) => {
              const via = [item.path, ...item.aliases].filter((p) => p !== chosen && routes[p]?.includes(a))
              const through = a === 'Claude Code' && !routes[chosen]?.includes(a) ? item.imported_by : []
              return (
                <button
                  key={a}
                  className="line"
                  onClick={() => go({ file: '', page: 'overview', agent: a, query: '' })}
                >
                  <Worker agent={a} size={18} />
                  <span>{a}</span>
                  <small className="cut" title={[...via, ...through].join('\n')}>
                    {[...via, ...through].map((p) => 'through ' + display(p)).join(', ')}
                  </small>
                </button>
              )
            })}
            {!item.readers.length && <p>No tool reads this file.</p>}
          </div>
          {item.locked && (
            <div>
              <h3>Read-only here</h3>
              <p>{item.locked}</p>
            </div>
          )}
          {item.warning && (
            <div>
              <h3>Needs a look</h3>
              <p className="warn">{item.warning}</p>
            </div>
          )}
          {!file && (
            <button className="secondary" onClick={() => open(chosen)}>
              Open <ArrowRight />
            </button>
          )}
        </>
      ) : (
        <p>Pick a file to see where it is and which tools read it.</p>
      )}
    </aside>
  )
  const openCopyInstruction = (sourcePath: string, targetAgent: Agent, selection = '') => {
    const source = files[sourcePath]
    const destPath = data.inventory.destinations[targetAgent]
    const target = files[destPath]
    if (!source || !target) return
    if (target.locked) return setError(target.locked)
    if (unsaved(destPath)) return setError('Save or discard your edits in ' + basename(destPath) + ' first.')
    const sourceText = sourcePath === file ? text : (source.text ?? '')
    const body = (selection.trim() || sourceText).replace(frontMatter, '').trim()
    if (!body) return setError('Select some instruction text first.')
    const rule = body.replace(/\r\n/g, '\n')
    const before = target.text
    const transfer =
      source.kind === 'style'
        ? 'This copies the style as always-on instructions. Claude’s style selector and metadata stay behind.'
        : 'Copying ' +
          (selection.trim() ? 'selected text' : 'the instruction body') +
          ' as general instructions. Check paths, imports and tool-specific commands. Scopes and metadata do not carry over.'
    setPlacement({
      profile: w.selected,
      draft: w.draft,
      rule,
      transfer,
      edits: [{ path: destPath, before, position: '', after: insert(before ?? '', rule, '') }],
    })
  }
  const newProfile = (from = w.active, starterName?: string) => {
    setError('')
    setForm({
      kind: 'duplicate',
      scope: '',
      profile: from,
      paths: [],
      starter: starterName,
      omit: [],
      name: unused(starterName || 'Experimental', w.personal),
    })
  }
  const newSnapshot = () => {
    setError('')
    setForm({
      kind: 'duplicate',
      scope,
      profile: 0,
      paths: skills.filter(([p, v]) => v.path === p && !v.aliases.length).map(([p]) => p),
      name: unused('Checkpoint', w.profiles),
    })
  }
  const projects = [...data.recent].sort(
    (a, b) => basename(a.path).localeCompare(basename(b.path)) || a.path.localeCompare(b.path),
  )
  /** The folder above, when two projects share a name. */
  const above = (path: string) =>
    projects.some((p) => p.path !== path && basename(p.path) === basename(path))
      ? basename(path.slice(0, -basename(path).length - 1))
      : ''
  const setups = (list: Profile[], place: string) =>
    list
      .filter((p) => !p.archived)
      .map((p) => {
        const here = place === scope && w.selected === p.id
        const live = !place && p.id === w.active
        return (
          <div
            className={'bar navrow' + (place ? ' under' : '')}
            key={p.id}
            data-profile={place === scope ? p.id : undefined}
          >
            <button
              className="grow"
              aria-current={here ? 'location' : undefined}
              onClick={() => reset(place, live ? 0 : p.id)}
            >
              {place ? <History /> : <span className="letter">{p.name[0]}</span>}
              <span className="cut">{p.name}</span>
              <i />
              {live && <small className="live">In use</small>}
            </button>
            <Menu title={'Options for ' + p.name} label={<Ellipsis />}>
              {!place && !live && <button onClick={() => use(p.id)}>Use this profile…</button>}
              <button onClick={() => setForm({ kind: 'rename', name: p.name, profile: p.id, scope: place })}>
                Rename…
              </button>
              {!place && <button onClick={() => newProfile(p.id)}>Duplicate…</button>}
              {!live && (
                <button onClick={() => manage({ kind: 'archive', profile: p.id, scope: place })}>
                  Archive
                </button>
              )}
            </Menu>
          </div>
        )
      })
  const archive = (list: Profile[], place: string) =>
    list.some((p) => p.archived) && (
      <details>
        <summary>Archived</summary>
        {list
          .filter((p) => p.archived)
          .map((p) => (
            <div className="bar navrow" key={p.id}>
              <span className="grow cut">{p.name}</span>
              <Menu title={'Options for ' + p.name} label={<Ellipsis />}>
                <button onClick={() => manage({ kind: 'restore profile', profile: p.id, scope: place })}>
                  Bring back
                </button>
                <button
                  onClick={() =>
                    setForm({ kind: 'delete profile', name: p.name, profile: p.id, scope: place })
                  }
                >
                  Delete…
                </button>
              </Menu>
            </div>
          ))}
      </details>
    )
  const navigation = (
    <>
      <button title="Show or hide the sidebar" onClick={() => setLeft(!left)}>
        <PanelLeft />
      </button>
      {left && <strong data-tauri-drag-region>Tackroom</strong>}
      <button title="Back" disabled={!back.length} onClick={() => go(back.at(-1)!, -1)}>
        <ArrowLeft />
      </button>
      <button title="Forward" disabled={!forward.length} onClick={() => go(forward.at(-1)!, 1)}>
        <ArrowRight />
      </button>
    </>
  )
  const sidebar = (
    <aside className="side">
      <div className="brand bar" data-tauri-drag-region>
        {navigation}
        <i data-tauri-drag-region />
      </div>
      <div className="search bar">
        <Search />
        <input
          placeholder="Search"
          aria-label="Search"
          value={query}
          ref={search}
          onKeyDown={(e) => {
            if (!q) return
            if (e.key === 'Enter' && shown.length) {
              e.preventDefault()
              open(shown[0][0])
            }
            if (e.key === 'ArrowDown') {
              e.preventDefault()
              document.querySelector<HTMLButtonElement>('.rows .entry')?.focus()
            }
          }}
          onChange={(e) => {
            const next: View = { ...view, file: '', page: 'overview', agent: null, query: e.target.value }
            if (query) setView(next)
            else go(next)
          }}
        />
        {query ? (
          <button aria-label="Clear search" onClick={() => setView({ ...view, query: '' })}>
            <X />
          </button>
        ) : (
          <kbd>⌘K</kbd>
        )}
      </div>
      <nav>
        {(Object.keys(nav) as (keyof typeof nav)[]).map((k) => {
          const Icon = nav[k]
          const count =
            k === 'mcp'
              ? new Set(data.inventory.mcps.map((m) => m.name)).size
              : k in kinds
                ? entries.filter(([, v]) => v.kind === k).length
                : null
          return (
            <button
              key={k}
              aria-pressed={page === k && !query && !(k === 'overview' && !!agent)}
              onClick={() => go({ page: k, query: '', agent: null, file: '' })}
            >
              <Icon />
              {labels[k]}
              <i />
              {count !== null && <small>{count}</small>}
            </button>
          )
        })}
      </nav>
      <section aria-label="Personal">
        <div className="bar sectiontitle">
          Personal <i />
          <small>In every project</small>
        </div>
        {setups(w.personal, '')}
        {archive(w.personal, '')}
        <button className="quiet" onClick={() => newProfile()}>
          <Plus />
          New profile…
        </button>
      </section>
      <section aria-label="Projects">
        <div className="bar sectiontitle">
          Projects <i />
          <small>Only in that folder</small>
        </div>
        {projects.map(({ path, gone, auto }) => (
          <div key={path}>
            <div className="bar navrow">
              <button
                className="grow"
                title={gone ? 'Moved or deleted · ' + path : path}
                disabled={gone}
                aria-current={path === scope && !w.draft ? 'location' : undefined}
                onClick={() => reset(path)}
              >
                <FolderOpen />
                <span className="cut">{basename(path)}</span>
                <small className="cut">{gone ? 'Folder is gone' : above(path) || (auto ? 'Recent' : '')}</small>
              </button>
              <Menu title={'Options for ' + basename(path)} label={<Ellipsis />}>
                {!gone && <button onClick={() => reveal(path)}>Show in Finder</button>}
                {path === scope && !w.draft && <button onClick={newSnapshot}>Save a snapshot…</button>}
                <button title="Its files stay" onClick={() => manage({ kind: 'forget', paths: [path] })}>
                  Remove from this list
                </button>
              </Menu>
            </div>
            {path === scope && setups(w.profiles, scope)}
            {path === scope && archive(w.profiles, scope)}
          </div>
        ))}
        <button className="quiet" onClick={project}>
          <Plus />
          Add projects…
        </button>
      </section>
      <i />
      <button className="quiet" onClick={capture}>
        <SquarePen />
        Quick rule
        <i />
        <kbd>{data.shortcut ? '⇧⌘Space' : '⌘N'}</kbd>
      </button>
    </aside>
  )
  const starter = starters.find((s) => s.name === form?.starter)
  const additions = starter
    ? [
        {
          id: 'instructions',
          title: 'Personal instructions',
          Icon: icons.instruction,
          text: starter.rule,
          steps: [],
        },
        ...starter.skills.map((id) => {
          const skill = catalog.skills[id as keyof typeof catalog.skills]
          return { id, title: 'tackroom-' + id, Icon: icons.skill, text: skill.trigger, steps: skill.steps }
        }),
        {
          id: 'style',
          title: 'tackroom-' + starter.style.slug,
          Icon: icons.style,
          text: starter.style.text,
          steps: [],
        },
      ]
    : []
  const included = additions.filter(({ id }) => !form?.omit?.includes(id)).length
  const emptyStarter = !!starter && !included
  function submit() {
    if (!form || busy || emptyStarter) return
    if (form.kind === 'export') {
      void attempt(async () => {
        const out = await invoke<string | null>('export_setup', {
          profile: w!.selected,
          includeSecrets,
        })
        setForm(undefined)
        if (out) setToast({ text: 'Exported ' + basename(out) })
      })
      return
    }
    if (form.kind !== 'clear history' && !form.name?.trim()) return
    if (['rename', 'clear history', 'delete profile'].includes(form.kind)) void manage(form)
    else if (form.kind === 'style') {
      const title = form.name!.trim(),
        slug = title
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, '-')
          .replace(/^-|-$/g, '')
      if (!slug || !style.trim()) {
        setError('Enter a style name and its text.')
        return
      }
      void preview({
        kind: 'edit',
        edits: [
          {
            path: styles + '/' + slug + '.md',
            before: null,
            after:
              '---\nname: ' +
              JSON.stringify(title) +
              '\nkeep-coding-instructions: ' +
              keep +
              '\n---\n\n' +
              style.trim() +
              '\n',
          },
        ],
      })
    } else void direct(form)
  }
  const result = review?.result
  const whole = review?.req.kind === 'switch' ? grouped(result!.changes).filter((d) => d.whole) : []
  const texts = (result?.changes ?? []).filter((c) => !whole.some((d) => d.list.includes(c)))
  const again = (part: Partial<Request>) => preview({ ...review!.req, ...part }, review!.key)
  const modal =
    review && result ? (
      <Modal
        busy={busy}
        title={
          review.req.kind === 'duplicate'
            ? 'What will be saved'
            : review.req.kind === 'switch'
              ? 'Use ' + w.personal.find((p) => p.id === review.req.profile)?.name
              : review.req.kind.startsWith('skill ')
                ? (review.req.kind === 'skill off' ? 'Turn off ' : 'Turn on ') + some(review.req.paths!)
                : review.req.kind === 'link instruction'
                  ? 'Share with ' + review.req.agent
                  : review.req.kind === 'mcp copy'
                    ? 'Copy ' + review.req.name + ' to ' + review.req.agent
                    : review.req.kind === 'mcp off'
                      ? 'Turn off ' + review.req.name
                      : review.req.kind === 'mcp on'
                        ? 'Turn on ' + review.req.name
                        : review.req.kind === 'mcp remove'
                          ? 'Remove ' + review.req.name
                          : review.req.kind === 'mcp save'
                            ? 'Save MCP server ' + review.req.name
                            : review.req.kind === 'copy'
                              ? 'Copy to ' + review.req.agent
                              : review.req.kind === 'undo'
                                ? 'Undo this change'
                                : 'Review changes'
        }
        close={() => {
          setReview(undefined)
          setError('')
        }}
      >
        <div className="flow">
          <p>
            {review.req.kind === 'duplicate'
              ? plural(result.changes.length, 'file') +
                ' · ' +
                size(result.changes.reduce((n, c) => n + c.bytes, 0)) +
                '. Kept in Tackroom as ' +
                review.req.name +
                '. Your own files stay as they are.'
              : result.draft
                ? 'Only changes ' +
                  w.profiles.find((p) => p.id === result.draft)?.name +
                  '. Your tools see it once you use that profile.'
                : review.req.kind === 'skill off'
                  ? 'Takes it away from ' +
                    agents.filter((a) => result.changes.some((c) => c.readers.includes(a))).join(', ') +
                    '. Tackroom keeps a full copy, and you can turn it back on here.'
                  : review.req.kind === 'skill on'
                    ? 'Puts it back exactly as it was.'
                    : !result.changes.length && review.req.kind === 'switch'
                      ? 'Both have the same files, so nothing changes on disk.'
                      : (texts.length
                          ? 'Changes ' +
                            plural(texts.length, review.req.kind === 'copy' ? 'folder' : 'file') +
                            '. '
                          : '') + 'You can undo it. New sessions pick it up.'}
          </p>
          {w.generation !== review.generation && (
            <p className="note warn">Something else was saved in the meantime. Go back and review again.</p>
          )}
          {result.blocks.map((n) => (
            <p key={n} className="note warn">
              <AlertCircle /> {n}
            </p>
          ))}
          {result.notes.map((n, i) => (
            <p key={i} className={n.startsWith('Check') ? 'warn' : ''}>
              {n.replaceAll(data.home, '~')}
            </p>
          ))}
          {review.req.kind === 'copy' && (
            <details className="options" open={result.blocks.length > 0 || undefined}>
              <summary>Options</summary>
              {review.req.paths!.length === 1 && (
                <label>
                  New name
                  <input
                    type="text"
                    value={name}
                    placeholder={files[review.req.paths![0]]?.name}
                    onChange={(e) => setName(e.target.value)}
                  />
                  {name !== (review.req.name ?? '') && (
                    <button className="secondary" onClick={() => again({ name })}>
                      Use name
                    </button>
                  )}
                </label>
              )}
              <label>
                <input
                  type="checkbox"
                  checked={!!review.req.replace}
                  onChange={(e) => again({ replace: e.target.checked })}
                />
                Replace a skill that is already there
              </label>
              {!w.draft && review.req.agent === 'Codex' && !result.draft && (
                <label>
                  <input
                    type="checkbox"
                    checked={!!review.req.link}
                    onChange={(e) => again({ link: e.target.checked })}
                  />
                  Share one copy by link, so an edit reaches both
                </label>
              )}
              {many && (
                <label>
                  Save in
                  <select
                    value={review.req.profile}
                    onChange={(e) => again({ profile: Number(e.target.value), link: false })}
                  >
                    {scope && <option value={0}>Project files</option>}
                    {w.profiles
                      .filter((p) => !p.archived)
                      .map((p) => (
                        <option value={p.id} key={p.id}>
                          {p.name}
                          {p.id === w.active && ' · in use'}
                        </option>
                      ))}
                  </select>
                </label>
              )}
            </details>
          )}
          {[true, false].map((off) => {
            const names = whole.filter((d) => d.off === off).map((d) => d.name)
            return (
              names.length > 0 && (
                <p key={String(off)}>
                  {off ? 'Turns off ' : 'Turns on '}
                  <b>{names.join(', ')}</b>
                </p>
              )
            )
          })}
          {texts.map((c) =>
            review.req.kind === 'duplicate' || review.req.kind.startsWith('skill ') ? (
              <code key={c.path}>
                {display(c.path)}
                {review.req.kind === 'duplicate' && ' · ' + (c.bytes ? size(c.bytes) : 'no file yet')}
              </code>
            ) : (
              <Difference key={c.path} change={c} display={display} />
            ),
          )}
          {review.req.kind !== 'copy' && result.changes.some((c) => c.conflict) && (
            <label>
              <input
                type="checkbox"
                checked={!!review.req.replace}
                onChange={(e) => again({ replace: e.target.checked })}
              />
              Use the new version for the files that changed in both places
            </label>
          )}
          {(review.req.kind === 'mcp copy' || review.req.kind === 'link instruction') &&
            result.blocks.length > 0 && (
              <label>
                <input
                  type="checkbox"
                  checked={!!review.req.replace}
                  onChange={(e) => again({ replace: e.target.checked })}
                />
                Replace what is already there
              </label>
            )}
          {!result.changes.length && result.blocked && !result.notes.length && !result.blocks.length && (
            <p>Nothing to change.</p>
          )}
        </div>
        {err}
        <footer>
          <button
            disabled={busy}
            onClick={() => {
              setReview(undefined)
              setError('')
            }}
          >
            Back
          </button>
          <i />
          <button
            className="primary"
            disabled={
              busy ||
              result.blocked ||
              w.generation !== review.generation ||
              (review.req.kind === 'copy' && name !== (review.req.name ?? ''))
            }
            onClick={confirm}
          >
            {busy
              ? 'Saving…'
              : review.req.kind === 'duplicate'
                ? 'Save ' + review.req.name
                : review.req.kind === 'switch'
                  ? 'Use it'
                  : review.req.kind.startsWith('skill ')
                    ? review.req.kind === 'skill off'
                      ? 'Turn off'
                      : 'Turn on'
                    : review.req.kind === 'undo'
                      ? 'Undo'
                      : result.draft
                        ? 'Save in ' + w.profiles.find((p) => p.id === result.draft)?.name
                        : 'Apply changes'}{' '}
            <kbd>⌘↩</kbd>
          </button>
        </footer>
      </Modal>
    ) : placement ? (
      <PlacementEditor
        draft={placement}
        update={setPlacement}
        data={data}
        display={display}
        busy={busy}
        error={err}
        close={() => {
          setPlacement(undefined)
          setError('')
        }}
        review={() =>
          preview({ kind: 'edit', edits: placement.edits }, placement.transfer ? 'transfer' : 'compose')
        }
      />
    ) : form ? (
      <Modal
        title={
          (
            {
              duplicate: form.scope ? 'Save a snapshot' : 'New profile',
              rename: 'Rename',
              'delete profile': 'Delete ' + form.name + '?',
              style: 'New output style',
              'clear history': 'Clear history?',
              export: 'Export portable setup',
            } as Record<string, string>
          )[form.kind]
        }
        close={() => {
          setForm(undefined)
          setError('')
        }}
      >
        <div className="flow">
          {form.kind === 'export' ? (
            <>
              <p>
                Saves your instructions, skills, output styles and MCP server definitions from{' '}
                <b>{prefix}</b> into a portable <code>.tackroom.json</code> file. Importing on another Mac
                always opens as a draft first.
              </p>
              <label>
                <input
                  type="checkbox"
                  checked={includeSecrets}
                  onChange={(e) => setIncludeSecrets(e.target.checked)}
                />
                Include MCP environment variable values (leave unchecked to redact secrets)
              </label>
            </>
          ) : form.kind === 'clear history' ? (
            <p>
              Deletes every saved version and every Undo, for Personal and all projects, and frees{' '}
              {size(w.storage)}. Your files stay as they are. You can't take this back.
            </p>
          ) : form.kind === 'delete profile' ? (
            <p>
              Deletes its rules, its copies of skills and its history. The files your tools use now stay as
              they are. You can't take this back.
            </p>
          ) : (
            <input
              type="text"
              aria-label="Name"
              placeholder={form.kind === 'style' ? 'Style name' : 'Name'}
              value={form.name ?? ''}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              onKeyDown={(e) => {
                if (e.key !== 'Enter' || e.metaKey || e.ctrlKey || e.nativeEvent.isComposing) return
                if (form.kind !== 'style') submit()
              }}
            />
          )}
          {form.kind === 'style' && (
            <>
              <textarea
                value={style}
                aria-label="Style text"
                onChange={(e) => setStyle(e.target.value)}
                placeholder="How should Claude answer?"
              />
              <label>
                <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> Keep
                Claude's own coding instructions
              </label>
            </>
          )}
          {form.kind === 'duplicate' && (
            <>
              <p>
                {form.scope
                  ? 'Saves how the project files are now, so you can compare or go back later. Pick the skills to keep with it.'
                  : 'Starts as a copy of ' +
                    w.personal.find((p) => p.id === form.profile)?.name +
                    '. Change its rules and turn skills off. Your tools keep using ' +
                    w.active_name +
                    ' until you say so. It stays on this Mac, not encrypted.'}
              </p>
              {!form.scope && form.profile === w.active && (
                <div className="bar wrap">
                  <label>
                    Starting point
                    <select
                      value={form.starter ?? ''}
                      onChange={(e) => {
                        setError('')
                        const choice = e.target.value
                        const automatic = form.name === unused(form.starter || 'Experimental', w.personal)
                        setForm({
                          ...form,
                          starter: choice,
                          omit: [],
                          name: automatic ? unused(choice || 'Experimental', w.personal) : form.name,
                        })
                      }}
                    >
                      <option value="">Copy only</option>
                      {[...new Set(starters.map((s) => s.group))].map((group) => (
                        <optgroup key={group} label={group}>
                          {starters
                            .filter((s) => s.group === group)
                            .map((s) => (
                              <option key={s.name}>{s.name}</option>
                            ))}
                        </optgroup>
                      ))}
                    </select>
                  </label>
                  <i />
                  {starter ? (
                    <small className={emptyStarter ? 'warn' : ''}>
                      {emptyStarter
                        ? 'Select at least one item'
                        : included + ' of ' + additions.length + ' included'}
                    </small>
                  ) : (
                    <small>{starters.length} templates available</small>
                  )}
                </div>
              )}
              {starter && (
                <section key={starter.name} className="starter">
                  <h2>{starter.summary}</h2>
                  {additions.map(({ id, Icon, title, text, steps }) => (
                    <div className="bar" key={id}>
                      <input
                        type="checkbox"
                        aria-label={'Include ' + title}
                        checked={!form.omit?.includes(id)}
                        onChange={() => {
                          setError('')
                          setForm({ ...form, omit: toggle(form.omit ?? [], id) })
                        }}
                      />
                      <details className="grow">
                        <summary>
                          <Icon /> {title}
                          <small>
                            {id === 'style'
                              ? 'Claude output style'
                              : steps.length
                                ? 'Skill'
                                : 'All tools'}
                          </small>
                        </summary>
                        <p>{text}</p>
                        {steps.length > 0 && (
                          <ol>
                            {steps.map((step) => (
                              <li key={step}>{step}</li>
                            ))}
                          </ol>
                        )}
                      </details>
                    </div>
                  ))}
                  <p>
                    Skills go to Claude and the shared folder for Codex, Cursor, Antigravity and Copilot. Choose
                    the style in Claude with <kbd>/output-style</kbd>.
                  </p>
                </section>
              )}
              {(form.scope ? skills : []).map(([p, v]) => {
                const shared = v.path !== p || v.aliases.length > 0
                return (
                  <label key={p} title={p}>
                    <input
                      type="checkbox"
                      disabled={shared}
                      checked={form.paths?.includes(p)}
                      onChange={() => setForm({ ...form, paths: toggle(form.paths!, p) })}
                    />
                    {v.name} <small>{shared ? 'Shared by link, so it stays out' : display(p)}</small>
                  </label>
                )
              })}
            </>
          )}
        </div>
        {err}
        <footer>
          <i />
          <button
            className="primary"
            disabled={
              busy ||
              emptyStarter ||
              (form.kind !== 'clear history' && form.kind !== 'export' && !form.name?.trim())
            }
            onClick={submit}
          >
            {(
              {
                rename: 'Rename',
                'clear history': 'Clear history',
                'delete profile': 'Delete',
                export: 'Export…',
                duplicate: form.scope ? 'Save' : 'Create',
              } as Record<string, string>
            )[form.kind] ?? 'Review'}
          </button>
        </footer>
      </Modal>
    ) : compareFiles ? (
      <Modal
        title={`${files[compareFiles[0]]?.name ?? basename(compareFiles[0])} vs ${files[compareFiles[1]]?.name ?? basename(compareFiles[1])}`}
        close={() => setCompareFiles(null)}
      >
        <div className="flow">
          <div className="bar wrap">
            <code>{display(compareFiles[0])}</code>
            <small>→</small>
            <code>{display(compareFiles[1])}</code>
          </div>
          <Comparison
            edit={{
              path: compareFiles[1],
              before: files[compareFiles[0]]?.text ?? '',
              after: files[compareFiles[1]]?.text ?? '',
            }}
          />
        </div>
        <footer>
          <button onClick={() => open(compareFiles[0])}>Open {files[compareFiles[0]]?.name}</button>
          <button onClick={() => open(compareFiles[1])}>Open {files[compareFiles[1]]?.name}</button>
          <i />
          <button className="primary" onClick={() => setCompareFiles(null)}>
            Done
          </button>
        </footer>
      </Modal>
    ) : null
  const recovery = w.recovery && (
    <div className="error">
      <b>A save was cut off half way. Saving is paused until you choose.</b>
      <pre>{w.recovery.replaceAll(data.home, '~')}</pre>
      <div className="bar wrap">
        <button className="secondary" onClick={() => manage({ kind: 'retry' })}>
          Put everything back
        </button>
        <button className="secondary" onClick={() => manage({ kind: 'keep external' })}>
          Put back all but the files another app changed
        </button>
      </div>
    </div>
  )
  const note = toast && (
    <div className="toast" role="status">
      {toast.readers?.length ? toast.readers.map((a) => <Worker key={a} agent={a} size={18} />) : <Check />}
      <span>{toast.text}</span>
      {!!toast.undo && !compact && (
        <button
          className="secondary"
          disabled={busy}
          onClick={() => direct({ kind: 'undo', id: toast.undo! })}
        >
          Undo
        </button>
      )}
    </div>
  )
  if (compact)
    return (
      <div className="capture">
        <div className="bar" data-tauri-drag-region>
          <h2 data-tauri-drag-region>Quick rule</h2>
          <i data-tauri-drag-region />
          <select aria-label="Place" value={scope} onChange={(e) => reset(e.target.value)}>
            <option value="">Personal</option>
            {projects.map(({ path, gone }) => (
              <option key={path} value={path} disabled={gone}>
                {basename(path)}
                {above(path) && ' · ' + above(path)}
              </option>
            ))}
          </select>
          <button title="Add projects…" aria-label="Add projects" onClick={project}>
            <FolderOpen />
          </button>
          {many && (
            <select
              aria-label="Profile"
              value={w.selected}
              onChange={(e) => reset(scope, Number(e.target.value))}
            >
              {scope && <option value={0}>Project files</option>}
              {w.profiles
                .filter((p) => !p.archived)
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
            </select>
          )}
        </div>
        {!modal && err}
        {recovery}
        {composer}
        {modal}
        {note}
      </div>
    )
  return (
    <div className={'shell' + (dragging ? ' dragging' : '') + (busy ? ' busy' : '')}>
      {left && sidebar}
      <main>
        <header data-tauri-drag-region className={'bar ' + (!left ? 'inset' : '')}>
          {!left && navigation}
          <span className="cut">{basename(scope) || 'Personal'}</span>
          {many && (
            <>
              <span className="slash">/</span>
              <span className="cut">{prefix}</span>
            </>
          )}
          {(file || !home) && (
            <>
              <span className="slash">/</span>
              <b className="cut">
                {file
                  ? (current?.name ?? basename(file))
                  : q
                    ? 'Search'
                    : page === 'overview'
                      ? agent
                      : labels[page]}
              </b>
            </>
          )}
          <i data-tauri-drag-region />
          {!left && (
            <button
              title="Search"
              onClick={() => {
                setLeft(true)
                setTimeout(() => search.current?.select(), 30)
              }}
            >
              <Search />
            </button>
          )}
          <button
            title="Look again"
            aria-label="Look again"
            onClick={() => {
              setError('')
              void refresh()
            }}
          >
            <RefreshCw />
          </button>
          <button title="Details" aria-label="Details" aria-pressed={right} onClick={() => setRight(!right)}>
            <PanelRight />
          </button>
        </header>
        {!modal && err}
        {recovery}
        <div className="work">
          <div className="center">
            {w.draft && (
              <div className="bar wrap banner">
                <span>
                  <b>{prefix}</b>{' '}
                  {scope
                    ? 'is a saved copy. The project itself stays as it is.'
                    : 'is not in use. Your tools follow ' + w.active_name + '.'}
                </span>
                <i />
                <button
                  className="secondary"
                  aria-pressed={page === 'compare'}
                  onClick={() =>
                    go({
                      file: '',
                      query: '',
                      agent: null,
                      page: page === 'compare' ? 'overview' : 'compare',
                    })
                  }
                >
                  <GitCompareArrows />
                  {differences.length ? plural(differences.length, 'difference') : 'No differences'}
                </button>
                {!scope && (
                  <button className="primary" disabled={busy} onClick={() => use(w.selected)}>
                    Use this profile…
                  </button>
                )}
              </div>
            )}
            <article ref={scroll}>
              {file ? (
                editor || <p>This file is gone.</p>
              ) : page === 'history' ? (
                history
              ) : page === 'compare' ? (
                compare
              ) : page === 'mcp' ? (
                <McpPage
                  data={data}
                  visible={activeTools}
                  scope={scope}
                  preview={preview}
                  busy={busy}
                />
              ) : home ? (
                <Home
                  data={data}
                  visible={activeTools}
                  scope={scope}
                  open={open}
                  personal={(p) => go({ ...first, file: p })}
                  list={(a, only) => go({ agent: a, page: only ? 'skill' : 'overview' })}
                  write={(a) => {
                    localStorage.setItem('targets', JSON.stringify([a]))
                    setReload(reload + 1)
                    setTimeout(
                      () => document.querySelector<HTMLTextAreaElement>('.composer textarea')?.focus(),
                      30,
                    )
                  }}
                  undo={undo}
                  history={() => go({ page: 'history' })}
                  stylesPage={() => go({ page: 'style', agent: null, file: '', query: '' })}
                  skillsPage={() => go({ page: 'skill', agent: null, file: '', query: '' })}
                  instructionsPage={() => go({ page: 'instruction', agent: null, file: '', query: '' })}
                  mcpPage={() => go({ page: 'mcp', agent: null, file: '', query: '' })}
                  copySkill={(p, target) => void copy([p], target)}
                  copyRule={(sourcePath, target) => openCopyInstruction(sourcePath, target)}
                  linkRule={(sourcePath, target) =>
                    void preview({ kind: 'link instruction', paths: [sourcePath], agent: target })
                  }
                  comparePair={(leftPath, rightPath) => setCompareFiles([leftPath, rightPath])}
                  tryStarter={(starterName) => newProfile(w.active, starterName ?? starters[0]?.name)}
                  openProfile={(id) => reset('', id === w.active ? 0 : id)}
                  openPersonal={() => reset('')}
                  snapshot={newSnapshot}
                  showTool={(a) => void manage({ kind: 'show tool', agent: a })}
                  hideTool={(a) => void manage({ kind: 'hide tool', agent: a })}
                  reveal={reveal}
                  exportSetup={() => {
                    setIncludeSecrets(false)
                    setForm({ kind: 'export' })
                  }}
                  importSetup={() =>
                    void attempt(async () => {
                      const id = await invoke<number | null>('import_setup')
                      if (id) {
                        reset('', id)
                        setToast({ text: 'Imported setup as draft' })
                      }
                    })
                  }
                  busy={busy}
                />
              ) : (
                list
              )}
            </article>
            {!file && page !== 'history' && page !== 'compare' && page !== 'mcp' && composer}
          </div>
          {right && inspector}
        </div>
      </main>
      {modal}
      {note}
    </div>
  )
}
createRoot(document.getElementById('root')!).render(<App />)
