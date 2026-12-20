import { FileText, Gem, WandSparkles } from 'lucide-react'

export const agents = ['Claude Code', 'Codex', 'Antigravity', 'Copilot'] as const
export type Agent = (typeof agents)[number]
export const kinds = { instruction: 'Instructions', skill: 'Skills', style: 'Output styles' }
export type Kind = keyof typeof kinds
export const icons = { instruction: FileText, skill: Gem, style: WandSparkles }
export type Item = {
  path: string
  aliases: string[]
  readers: Agent[]
  kind: Kind
  name: string
  description: string
  text: string | null
  warning: string | null
  locked: boolean
  modified: number
}
export type Revision = {
  id: number
  path: string
  source: string
  profile: string | null
  time: number
  deleted: boolean
}
export type Snapshot = {
  workspace: {
    active: number
    selected: number
    active_name: string
    draft: boolean
    generation: number
    storage: number
    profiles: Profile[]
    changes: Change[]
    recovery: string | null
    groups: { id: number; label: string; time: number }[]
  }
  inventory: {
    routes: Record<string, Agent[]>
    files: Record<string, Item>
    styles: string
    destinations: Record<Agent, string>
    alerts: string[]
  }
  home: string
  recent: string[]
  history: Revision[]
  shortcut: boolean
}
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
  paths?: string[]
  source?: number
  profile?: number
  agent?: Agent
  name?: string
  link?: boolean
  replace?: boolean
  id?: number
  edits?: Edit[]
}
export type Preview = { token: number; changes: Change[]; blocked: boolean; draft: number; notes: string[] }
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
      aria-label={agent}
      role="img"
      shapeRendering="crispEdges"
    >
      <path d={silhouettes[i]} fill="currentColor" />
      <path d={i === 3 ? 'M3 8H9V9H11V8H17V13H11V11H9V13H3Z' : 'M4 8H16V13H4Z'} fill="#191922" />
      <path className="eyes" d="M6 9H8V12H6ZM12 9H14V12H12Z" fill="currentColor" />
      <path d="M4 14H16V15H4Z" opacity=".18" />
    </svg>
  )
}

export function Readers({ list }: { list: Agent[] }) {
  return (
    <span className="readers" title={'Possible readers · ' + (list.join(', ') || 'None')}>
      {list.map((agent) => (
        <span key={agent} className={'reader c' + agents.indexOf(agent)}>
          <Worker agent={agent} size={16} />
        </span>
      ))}
      {!list.length && 'Ignored'}
    </span>
  )
}
