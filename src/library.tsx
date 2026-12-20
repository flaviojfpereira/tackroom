import { useEffect, useRef, useState, type ReactNode } from 'react'
import { FileText, Gem, WandSparkles } from 'lucide-react'

export const agents = ['Claude Code', 'Codex', 'Cursor', 'Antigravity', 'Copilot'] as const
export type Agent = (typeof agents)[number]
export const kinds = { instruction: 'Instructions', skill: 'Skills', style: 'Output styles' }
export type Kind = keyof typeof kinds
export const icons = { instruction: FileText, skill: Gem, style: WandSparkles }
export type Item = {
  path: string
  aliases: string[]
  imported_by: string[]
  readers: Agent[]
  kind: Kind
  name: string
  description: string
  text: string | null
  warning: string | null
  locked: string | null
  modified: number
}
export type McpSpec = {
  transport: string
  command: string | null
  args: string[]
  url: string | null
  env: Record<string, string>
  enabled: boolean
}
export type McpEntry = {
  name: string
  agent: Agent
  path: string
  transport: string
  command: string | null
  args: string[]
  url: string | null
  env_keys: string[]
  enabled: boolean
  warning: string | null
}
export type OffMcp = {
  name: string
  agent: Agent
  transport: string
  command: string | null
  url: string | null
}
export type DotfilesRepo = {
  root: string
  name: string
  branch: string
  dirty: boolean
  tools: Agent[]
}
export type Revision = {
  id: number
  path: string
  source: string
  profile: string | null
  time: number
  deleted: boolean
}
export type Save = { id: number; label: string; detail: string; time: number; undo: boolean }
export type Snapshot = {
  workspace: {
    active: number
    selected: number
    active_name: string
    draft: boolean
    generation: number
    storage: number
    profiles: Profile[]
    personal: Profile[]
    off: Off[]
    off_mcps: OffMcp[]
    changes: Change[]
    recovery: string | null
    groups: Save[]
  }
  inventory: {
    routes: Record<string, Agent[]>
    files: Record<string, Item>
    styles: string
    destinations: Record<Agent, string>
    alerts: string[]
    active_style: string | null
    detected: Agent[]
    mcps: McpEntry[]
    dotfiles: DotfilesRepo[]
  }
  personal: (Pick<Item, 'path' | 'name' | 'kind' | 'readers'> & { lines: number; tokens: number })[]
  home: string
  recent: { path: string; gone: boolean; auto: boolean }[]
  history: Revision[]
  shortcut: boolean
  enabled_tools: Agent[]
  hidden_tools: Agent[]
}
export type Off = { id: string; name: string; description: string; readers: Agent[] }
export type Edit = { path: string; before: string | null; after: string | null; restore?: number }
export type Profile = { id: number; name: string; revision: number; archived: boolean; parent: number | null }
export type Change = Edit & {
  base: string | null
  conflict: boolean
  readers: Agent[]
  resources: string[]
  supporting: Edit[]
  bytes: number
}
export type Request = {
  kind: string
  starter?: string
  omit?: string[]
  scope?: string
  paths?: string[]
  source?: number
  profile?: number
  agent?: Agent
  agents?: Agent[]
  source_agent?: Agent
  mcp?: McpSpec
  remove_env?: string[]
  name?: string
  link?: boolean
  replace?: boolean
  id?: number
  edits?: Edit[]
}
export type Preview = {
  token: number
  changes: Change[]
  blocked: boolean
  blocks: string[]
  draft: number
  notes: string[]
}

/** Tools visible on this Mac: detected + user-enabled (minus hidden), or all tools on a clean Mac. */
export function visibleAgents(data: Snapshot): Agent[] {
  const present = new Set<Agent>([
    ...data.inventory.detected,
    ...data.enabled_tools,
    ...Object.values(data.inventory.files)
      .filter((v) => v.text !== null && v.readers.length === 1)
      .flatMap((v) => v.readers),
    ...data.inventory.mcps.map((m) => m.agent),
    ...data.workspace.off_mcps.map((m) => m.agent),
  ])
  const hidden = new Set(data.hidden_tools)
  const list = agents.filter((a) => present.has(a) && !hidden.has(a))
  return list.length ? list : [...agents]
}

export const plural = (n: number, s: string) => n + ' ' + s + (n === 1 ? '' : 's')
export const skillName = (path: string) => basename(path.replace(/\/SKILL\.md$/, ''))
export const basename = (path: string) => path.split(/[/\\]/).pop() || path
export function short(path: string, data: Snapshot, scope: string) {
  if (scope && path.startsWith(scope + '/')) return './' + path.slice(scope.length + 1)
  return path.startsWith(data.home + '/') ? '~' + path.slice(data.home.length) : path
}

export function when(seconds: number) {
  const age = Math.max(0, Math.floor(Date.now() / 1000 - seconds))
  if (age < 60) return 'Just now'
  if (age < 3600) return Math.floor(age / 60) + 'm ago'
  if (age < 86400) return Math.floor(age / 3600) + 'h ago'
  if (age < 604800) return Math.floor(age / 86400) + 'd ago'
  return new Date(seconds * 1000).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: age > 31536000 ? 'numeric' : undefined,
  })
}

const silhouettes = [
  'M4 5H16V6H18V9H20V13H18V15H16V17H14V15H6V17H4V15H2V13H0V9H2V6H4ZM7 3H13V5H7Z',
  'M6 3H14V4H16V6H18V8H20V13H18V15H15V17H12V15H8V17H5V15H2V13H0V8H2V6H4V4H6Z',
  'M3 3H17V5H19V14H17V16H14V17H12V15H8V17H6V16H3V14H1V5H3ZM7 1H13V3H7Z',
  'M2 2H4V4H6V6H8V5H12V6H14V4H16V2H18V9H19V14H16V16H14V17H12V15H8V17H6V16H4V14H1V9H2Z',
  'M9 2H11V5H16V7H18V9H20V13H18V14H16V16H13V17H11V15H9V17H7V16H4V14H2V13H0V9H2V7H4V5H9ZM8 1H12V3H8Z',
]
export function Worker({ agent, size = 19 }: { agent: Agent; size?: number }) {
  const i = agents.indexOf(agent)
  return (
    <svg
      className={'worker c' + i}
      viewBox="0 0 20 18"
      width={size}
      height={size * 0.9}
      aria-hidden
      shapeRendering="crispEdges"
    >
      <path d={silhouettes[i]} fill="currentColor" />
      <path d={i === 4 ? 'M3 8H9V9H11V8H17V13H11V11H9V13H3Z' : 'M4 8H16V13H4Z'} fill="#131318" />
      <path className="eyes" d="M6 9H8V12H6ZM12 9H14V12H12Z" fill="currentColor" />
      <path d="M4 14H16V15H4Z" opacity=".18" />
    </svg>
  )
}

export function Readers({ list, slots }: { list: Agent[]; slots?: boolean }) {
  const title = list.length ? 'Read by ' + list.join(', ') : 'No tool reads this'
  return (
    <span className="readers" role="img" aria-label={title} title={title}>
      {agents.map((agent) =>
        list.includes(agent) ? (
          <Worker key={agent} agent={agent} size={15} />
        ) : (
          slots && <span key={agent} className="slot" />
        ),
      )}
      {!list.length && !slots && 'Not read'}
    </span>
  )
}

export function Menu({
  label,
  title,
  className,
  children,
}: {
  label: ReactNode
  title?: string
  className?: string
  children: ReactNode
}) {
  const [open, setOpen] = useState(false)
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    ref.current!.querySelector<HTMLButtonElement>('.sheet button:not(:disabled)')?.focus()
    const away = (e: Event) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false)
    }
    document.addEventListener('pointerdown', away)
    return () => document.removeEventListener('pointerdown', away)
  }, [open])
  return (
    <div
      className="menu"
      ref={ref}
      onKeyDown={(e) => {
        if (!open) return
        if (e.key === 'Escape') {
          e.stopPropagation()
          setOpen(false)
          ref.current!.querySelector('button')!.focus()
        }
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault()
          const rows = [...ref.current!.querySelectorAll<HTMLButtonElement>('.sheet button:not(:disabled)')]
          rows[
            rows.indexOf(document.activeElement as HTMLButtonElement) + (e.key === 'ArrowDown' ? 1 : -1)
          ]?.focus()
        }
      }}
    >
      <button
        className={className}
        title={title}
        aria-label={title}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {label}
      </button>
      {open && (
        <div className="sheet" onClick={() => setOpen(false)}>
          {children}
        </div>
      )}
    </div>
  )
}
