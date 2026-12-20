import { AlertCircle, ArrowRight, Plus, WandSparkles } from 'lucide-react'
import {
  agents,
  basename,
  plural,
  Readers,
  short,
  when,
  Worker,
  type Agent,
  type Save,
  type Snapshot,
} from './library'

export function Saves({ list, undo, busy }: { list: Save[]; undo: (id: number) => void; busy: boolean }) {
  return (
    <div className="rows saves">
      {list.map((s) => (
        <div key={s.id} className="row bar">
          <b className="cut">{s.label}</b>
          <code className={'cut ' + (s.detail.startsWith('+') ? 'good' : '')}>{s.detail}</code>
          <i />
          <time title={new Date(s.time * 1000).toLocaleString()}>{when(s.time)}</time>
          <span className="act">
            {s.undo && (
              <button disabled={busy} onClick={() => undo(s.id)}>
                Undo…
              </button>
            )}
          </span>
        </div>
      ))}
    </div>
  )
}

export function Home({
  data,
  scope,
  open,
  personal,
  list,
  write,
  undo,
  history,
  busy,
}: {
  data: Snapshot
  scope: string
  open: (path: string) => void
  personal: (path: string) => void
  list: (agent: Agent, skills?: boolean) => void
  write: (agent: Agent) => void
  undo: (id: number) => void
  history: () => void
  busy: boolean
}) {
  const { files, alerts, active_style, destinations } = data.inventory
  const present = Object.entries(files).filter(([, v]) => v.text !== null)
  const problems = present.filter(([, v]) => v.warning)
  const display = (p: string) => short(p, data, scope)
  return (
    <>
      <h1>What each tool {data.workspace.draft ? 'would read' : 'reads'}</h1>
      <div className="stalls">
        {agents.map((a) => {
          const mine = present.filter(([, v]) => v.readers.includes(a))
          const texts = mine.filter(([, v]) => v.kind === 'instruction')
          const skills = mine.filter(([, v]) => v.kind === 'skill').length
          const also = data.personal.filter((p) => p.readers.includes(a))
          const rules = also.filter((p) => p.kind === 'instruction')
          const more = also.filter((p) => p.kind === 'skill').length
          const bad = mine.filter(([, v]) => v.warning).length
          const last = Math.max(0, ...mine.map(([, v]) => v.modified))
          return (
            <section key={a} className={'stall c' + agents.indexOf(a)} data-agent={a} aria-label={a}>
              <button className="stallhead" onClick={() => list(a)}>
                <Worker agent={a} size={30} />
                <b>{a}</b>
                <i />
                {bad > 0 && (
                  <small className="warn">
                    <AlertCircle /> {bad}
                  </small>
                )}
                <small>{last ? when(last) : ''}</small>
                <ArrowRight />
              </button>
              {texts.slice(0, 4).map(([p, v]) => (
                <button key={p} className="line" title={p} onClick={() => open(p)}>
                  <b>{v.name}</b>
                  <small className="cut">
                    {a === 'Claude Code' && v.imported_by.length
                      ? 'through ' + basename(v.imported_by[0])
                      : display(v.path)}
                  </small>
                  <i />
                  {v.warning && <AlertCircle className="warn" />}
                  {v.readers.length > 1 && <Readers list={v.readers.filter((r) => r !== a)} />}
                </button>
              ))}
              {texts.length > 4 && (
                <button className="line" onClick={() => list(a)}>
                  <small>and {texts.length - 4} more</small>
                </button>
              )}
              {!texts.length && files[destinations[a]] && !files[destinations[a]].locked && (
                <button className="line" onClick={() => write(a)}>
                  <Plus />
                  <small>No instructions yet. Write the first one.</small>
                </button>
              )}
              <div className="line foot">
                <button className="quiet" disabled={!skills} onClick={() => list(a, true)}>
                  {plural(skills, 'skill')}
                </button>
                {a === 'Claude Code' && (
                  <small className="cut" title="Switch it with /output-style in Claude Code">
                    <WandSparkles /> {active_style ?? 'Default'} style
                  </small>
                )}
              </div>
              {also.length > 0 && (
                <div className="line foot">
                  <small>Also personal</small>
                  {rules.slice(0, 2).map((p) => (
                    <button
                      key={p.path}
                      className="quiet cut"
                      title={p.path}
                      onClick={() => personal(p.path)}
                    >
                      {p.name}
                    </button>
                  ))}
                  {(rules.length > 2 || more > 0) && (
                    <small className="cut">
                      {[
                        rules.length > 2 && plural(rules.length - 2, 'more file'),
                        more && plural(more, 'skill'),
                      ]
                        .filter(Boolean)
                        .join(', ')}
                    </small>
                  )}
                </div>
              )}
            </section>
          )
        })}
      </div>
      {problems.length + alerts.length > 0 && (
        <section className="block">
          <h3>Needs a look</h3>
          <div className="rows">
            {problems.map(([p, v]) => (
              <div className="row bar" key={p}>
                <AlertCircle className="warn" />
                <button className="grow entry" onClick={() => open(p)}>
                  <b className="cut">{v.name}</b>
                  <small className="cut">{v.warning}</small>
                </button>
              </div>
            ))}
            {alerts.map((text) => (
              <div className="row bar" key={text}>
                <AlertCircle className="warn" />
                <small className="alert">{text.replaceAll(data.home, '~')}</small>
              </div>
            ))}
          </div>
        </section>
      )}
      {data.workspace.groups.length > 0 && (
        <section className="block">
          <div className="bar">
            <h3>Recent changes</h3>
            <i />
            <button className="quiet" onClick={history}>
              All changes <ArrowRight />
            </button>
          </div>
          <Saves list={data.workspace.groups.slice(0, 5)} undo={undo} busy={busy} />
        </section>
      )}
    </>
  )
}
