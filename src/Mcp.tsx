import { useState } from 'react'
import { AlertCircle, Check, Ellipsis, KeyRound, Plug, Plus } from 'lucide-react'
import { Modal } from './Editor'
import {
  agents,
  Menu,
  plural,
  Worker,
  type Agent,
  type McpEntry,
  type OffMcp,
  type Request,
  type Snapshot,
} from './library'

type Draft = {
  editing: boolean
  name: string
  transport: 'stdio' | 'http'
  command: string
  args: string
  url: string
  envText: string
  existingEnv: string[]
  removeEnv: string[]
  targets: Agent[]
}

function emptyDraft(visible: Agent[], initial?: McpEntry, allTargets?: Agent[]): Draft {
  if (!initial) {
    return {
      editing: false,
      name: '',
      transport: 'stdio',
      command: '',
      args: '',
      url: '',
      envText: '',
      existingEnv: [],
      removeEnv: [],
      targets: visible.slice(0, 1),
    }
  }
  return {
    editing: true,
    name: initial.name,
    transport: initial.transport === 'http' ? 'http' : 'stdio',
    command: initial.command ?? '',
    args: initial.args.join(' '),
    url: initial.url ?? '',
    envText: '',
    existingEnv: initial.env_keys,
    removeEnv: [],
    targets: allTargets?.length ? allTargets : [initial.agent],
  }
}

export function McpPage({
  data,
  visible,
  scope,
  preview,
  busy,
}: {
  data: Snapshot
  visible: Agent[]
  scope: string
  preview: (req: Request, key?: string) => void
  busy: boolean
}) {
  const [draft, setDraft] = useState<Draft | null>(null)
  const [formError, setFormError] = useState('')
  const disableActions = busy || !!data.workspace.recovery

  // Group live MCP entries by server name
  const grouped = [
    ...data.inventory.mcps
      .reduce((map, entry) => {
        const list = map.get(entry.name) ?? []
        list.push(entry)
        map.set(entry.name, list)
        return map
      }, new Map<string, McpEntry[]>())
      .entries(),
  ].sort((a, b) => a[0].localeCompare(b[0]))

  const offMcps: OffMcp[] = data.workspace.off_mcps
  const toggleTarget = (a: Agent) => {
    if (!draft) return
    setDraft({
      ...draft,
      targets: draft.targets.includes(a)
        ? draft.targets.filter((x) => x !== a)
        : [...draft.targets, a],
    })
  }

  function submitDraft() {
    if (!draft) return
    const name = draft.name.trim()
    if (!name) return setFormError('Enter a server name.')
    if (!draft.targets.length) return setFormError('Choose at least one tool.')
    if (draft.transport === 'stdio' && !draft.command.trim()) {
      return setFormError('Enter a command (for example: npx).')
    }
    if (draft.transport === 'http' && !draft.url.trim()) {
      return setFormError('Enter a server URL.')
    }
    const env: Record<string, string> = {}
    for (const raw of draft.envText.split('\n')) {
      const line = raw.trim()
      if (!line) continue
      const eq = line.indexOf('=')
      if (eq <= 0) return setFormError(`Use KEY=VALUE format for "${line}".`)
      env[line.slice(0, eq).trim()] = line.slice(eq + 1).trim()
    }
    const args =
      draft.transport === 'stdio'
        ? draft.args
            .trim()
            .split(/\s+/)
            .filter(Boolean)
        : []
    setFormError('')
    const req: Request = {
      kind: 'mcp save',
      name,
      agents: draft.targets,
      remove_env: draft.removeEnv,
      mcp: {
        transport: draft.transport,
        command: draft.transport === 'stdio' ? draft.command.trim() : null,
        args,
        url: draft.transport === 'http' ? draft.url.trim() : null,
        env,
        enabled: true,
      },
    }
    setDraft(null)
    preview(req)
  }

  return (
    <>
      <div className="bar wrap">
        <h1>MCP servers</h1>
        <small>{plural(grouped.length, 'server')}</small>
        <i />
        <small className="muted">
          {scope ? 'Saved in this project’s tool configs' : 'Edits native JSON and TOML configs directly'}
        </small>
        <button
          className="secondary"
          disabled={disableActions}
          onClick={() => {
            setFormError('')
            setDraft(emptyDraft(visible))
          }}
        >
          <Plus />
          Add server
        </button>
      </div>

      {grouped.length > 0 ? (
        <section className="panel-card" aria-label="MCP servers">
          <div className="mcp-grid" style={{ ['--cols' as string]: visible.length }}>
            <div className="mcp-row cov-head">
              <small>Server</small>
              {visible.map((a) => (
                <span key={a} className="cov-col-head" title={a}>
                  <Worker agent={a} size={16} />
                </span>
              ))}
              <span />
            </div>
            {grouped.map(([name, entries]) => {
              const lead = entries[0]
              const targetSummary =
                lead.transport === 'http'
                  ? (lead.url ?? '')
                  : [lead.command, ...lead.args].filter(Boolean).join(' ')
              const envKeys = [...new Set(entries.flatMap((e) => e.env_keys))]
              const presentAgents = entries.map((e) => e.agent)
              return (
                <div key={name} className="mcp-row">
                  <div className="mcp-meta">
                    <div className="bar">
                      <Plug />
                      <b className="cut">{name}</b>
                      <small className="tag">{lead.transport}</small>
                      {entries.some((e) => !e.enabled) && <small className="tag warm">Disabled</small>}
                      {entries.some((e) => e.warning) && (
                        <span title={entries.find((e) => e.warning)?.warning ?? ''}>
                          <AlertCircle className="warn" />
                        </span>
                      )}
                    </div>
                    <div className="bar wrap mcp-detail">
                      <code className="cut">{targetSummary}</code>
                      {envKeys.length > 0 && (
                        <small className="env-pill" title="Environment variable names (values stay hidden)">
                          <KeyRound /> {envKeys.join(', ')}
                        </small>
                      )}
                    </div>
                  </div>
                  {visible.map((a) => {
                    const hit = entries.find((e) => e.agent === a)
                    return hit ? (
                      <button
                        key={a}
                        className={
                          'cov-cell c' +
                          agents.indexOf(a) +
                          (hit.enabled ? ' has' : ' missing')
                        }
                        disabled={disableActions}
                        title={
                          hit.enabled
                            ? `${a} has ${name} · click to turn off`
                            : `${name} is disabled in ${a} · click to enable`
                        }
                        aria-label={
                          hit.enabled
                            ? `Turn off ${name} in ${a}`
                            : `Turn on ${name} in ${a}`
                        }
                        onClick={() =>
                          preview({
                            kind: hit.enabled ? 'mcp off' : 'mcp on',
                            name,
                            agent: a,
                          })
                        }
                      >
                        <Check />
                      </button>
                    ) : (
                      <button
                        key={a}
                        className={'cov-cell missing c' + agents.indexOf(a)}
                        disabled={disableActions}
                        title={`Copy ${name} from ${lead.agent} to ${a}`}
                        aria-label={`Copy ${name} to ${a}`}
                        onClick={() =>
                          preview({
                            kind: 'mcp copy',
                            name,
                            source_agent: lead.agent,
                            agent: a,
                          })
                        }
                      >
                        <Plus />
                      </button>
                    )
                  })}
                  <Menu title={'Options for ' + name} label={<Ellipsis />}>
                    <button
                      disabled={disableActions}
                      onClick={() => {
                        setFormError('')
                        setDraft(emptyDraft(visible, lead, presentAgents))
                      }}
                    >
                      Edit…
                    </button>
                    {!scope && (
                      <button
                        disabled={disableActions}
                        onClick={() =>
                          preview({ kind: 'mcp off', name, agents: presentAgents })
                        }
                      >
                        Turn off everywhere
                      </button>
                    )}
                    <button
                      disabled={disableActions}
                      onClick={() =>
                        preview({ kind: 'mcp remove', name, agents: presentAgents })
                      }
                    >
                      Remove…
                    </button>
                  </Menu>
                </div>
              )
            })}
          </div>
        </section>
      ) : (
        <p>
          No MCP servers found yet. Add one here to sync it across{' '}
          {visible.join(', ')} with a preview before saving.
        </p>
      )}

      {offMcps.length > 0 && (
        <section className="block">
          <h3>Turned off in this profile</h3>
          <div className="rows">
            {offMcps.map((m) => (
              <div className="row bar off" key={m.agent + ':' + m.name}>
                <Plug />
                <span className="bar grow">
                  <b className="cut">{m.name}</b>
                  <small className="cut">{m.url ?? m.command ?? m.transport}</small>
                  <i />
                  <Worker agent={m.agent} size={15} />
                  <small>{m.agent}</small>
                </span>
                <button
                  role="switch"
                  aria-checked={false}
                  aria-label={`Turn on ${m.name} in ${m.agent}`}
                  title="Turn on"
                  disabled={disableActions}
                  onClick={() => preview({ kind: 'mcp on', name: m.name, agent: m.agent })}
                />
              </div>
            ))}
          </div>
        </section>
      )}

      {draft && (
        <Modal
          title={draft.editing ? 'Edit ' + draft.name : 'Add MCP server'}
          busy={busy}
          close={() => {
            setDraft(null)
            setFormError('')
          }}
        >
          <div className="flow">
            <label>
              Server name
              <input
                type="text"
                aria-label="Server name"
                placeholder="context7"
                disabled={draft.editing}
                value={draft.name}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              />
            </label>
            <div className="bar wrap">
              <div className="seg" role="group" aria-label="Transport">
                <button
                  aria-pressed={draft.transport === 'stdio'}
                  onClick={() => setDraft({ ...draft, transport: 'stdio' })}
                >
                  Command (stdio)
                </button>
                <button
                  aria-pressed={draft.transport === 'http'}
                  onClick={() => setDraft({ ...draft, transport: 'http' })}
                >
                  URL (http)
                </button>
              </div>
            </div>
            {draft.transport === 'stdio' ? (
              <>
                <label>
                  Command
                  <input
                    type="text"
                    aria-label="Command"
                    placeholder="npx"
                    value={draft.command}
                    onChange={(e) => setDraft({ ...draft, command: e.target.value })}
                  />
                </label>
                <label>
                  Arguments
                  <input
                    type="text"
                    aria-label="Arguments"
                    placeholder="-y @upstash/context7-mcp"
                    value={draft.args}
                    onChange={(e) => setDraft({ ...draft, args: e.target.value })}
                  />
                </label>
              </>
            ) : (
              <label>
                Server URL
                <input
                  type="text"
                  aria-label="Server URL"
                  placeholder="https://mcp.example.com/sse"
                  value={draft.url}
                  onChange={(e) => setDraft({ ...draft, url: e.target.value })}
                />
              </label>
            )}
            {draft.existingEnv.length > 0 && (
              <div className="bar wrap">
                <small>Existing env keys (values preserved):</small>
                {draft.existingEnv.map((k) => {
                  const removing = draft.removeEnv.includes(k)
                  return (
                    <button
                      key={k}
                      className={'tag ' + (removing ? 'warm' : '')}
                      title={removing ? 'Click to keep' : 'Click to remove'}
                      onClick={() =>
                        setDraft({
                          ...draft,
                          removeEnv: removing
                            ? draft.removeEnv.filter((x) => x !== k)
                            : [...draft.removeEnv, k],
                        })
                      }
                    >
                      {removing ? '✕ ' : ''}
                      {k}
                    </button>
                  )
                })}
              </div>
            )}
            <label>
              Environment variables (KEY=VALUE, one per line)
              <textarea
                aria-label="Environment variables"
                rows={3}
                placeholder="API_KEY=..."
                value={draft.envText}
                onChange={(e) => setDraft({ ...draft, envText: e.target.value })}
              />
            </label>
            <div>
              <small>Apply to tools</small>
              <div className="bar wrap chips" style={{ marginTop: 6 }}>
                {visible.map((a) => (
                  <button
                    key={a}
                    className={'chip c' + agents.indexOf(a)}
                    aria-pressed={draft.targets.includes(a)}
                    onClick={() => toggleTarget(a)}
                  >
                    <Worker agent={a} size={15} />
                    {a}
                    {draft.targets.includes(a) && <Check />}
                  </button>
                ))}
              </div>
            </div>
          </div>
          {formError && <div className="error bar">{formError}</div>}
          <footer>
            <button onClick={() => setDraft(null)}>Cancel</button>
            <i />
            <button className="primary" disabled={busy} onClick={submitDraft}>
              Review changes
            </button>
          </footer>
        </Modal>
      )}
    </>
  )
}
