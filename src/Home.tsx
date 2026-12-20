import { useState } from 'react'
import {
  AlertCircle,
  ArrowRight,
  Check,
  Copy,
  Download,
  Ellipsis,
  FolderOpen,
  GitBranch,
  GitCompareArrows,
  Layers,
  Link2,
  Plug,
  Plus,
  Sparkles,
  Upload,
  WandSparkles,
} from 'lucide-react'
import { frontMatter, headings } from './Editor'
import {
  agents,
  basename,
  Menu,
  plural,
  Readers,
  short,
  when,
  Worker,
  type Agent,
  type Item,
  type Save,
  type Snapshot,
} from './library'
import catalog from './starters.json'

const featuredStarters = ['Everyday coding', 'Idea to feature', 'Ponytail', 'Grug']
  .map((name) => catalog.profiles.find((p) => p.name === name))
  .filter((p): p is (typeof catalog.profiles)[number] => !!p)

const HEAVY_TOKENS = 3000

function formatTokens(n: number) {
  if (n >= 1000) return '~' + (n / 1000).toFixed(1) + 'k tok'
  return '~' + n + ' tok'
}

function analyze(text: string | null) {
  if (!text) return { lines: 0, tokens: 0, sections: [] as string[], excerpt: '' }
  const body = text.replace(frontMatter, '')
  const rawLines = body.split(/\r?\n/)
  if (rawLines.at(-1) === '') rawLines.pop()
  const sections = headings(text.split(/\r?\n/))
    .map((h) => h.title.replace(/^#+\s*/, '').trim())
    .filter(Boolean)
  let fence = ''
  let excerpt = ''
  for (const line of rawLines) {
    const mark = /^\s*(```|~~~)/.exec(line)?.[1]
    if (mark) {
      fence = fence === mark ? '' : fence || mark
      continue
    }
    if (fence) continue
    const trimmed = line.trim()
    if (!trimmed || trimmed.startsWith('#') || trimmed.startsWith('@') || trimmed.startsWith('<!--')) continue
    excerpt = trimmed.replace(/^[-*+>\d.)\s]+/, '').trim()
    if (excerpt) break
  }
  const trimmedLen = body.trim().length
  const tokens = trimmedLen ? Math.max(1, Math.round(trimmedLen / 4)) : 0
  return { lines: rawLines.length, tokens, sections, excerpt }
}

function ruleTrigger(text: string | null) {
  const match = text && frontMatter.exec(text)?.[0].match(/^trigger:\s*([a-z_]+)/m)
  return match?.[1] ?? ''
}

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
  visible,
  scope,
  open,
  personal,
  list,
  write,
  undo,
  history,
  stylesPage,
  skillsPage,
  instructionsPage,
  mcpPage,
  copySkill,
  copyRule,
  linkRule,
  comparePair,
  tryStarter,
  openProfile,
  openPersonal,
  snapshot,
  showTool,
  hideTool,
  reveal,
  exportSetup,
  importSetup,
  busy,
}: {
  data: Snapshot
  visible: Agent[]
  scope: string
  open: (path: string) => void
  personal: (path: string) => void
  list: (agent: Agent, skills?: boolean) => void
  write: (agent: Agent) => void
  undo: (id: number) => void
  history: () => void
  stylesPage: () => void
  skillsPage: () => void
  instructionsPage: () => void
  mcpPage: () => void
  copySkill: (path: string, target: Agent) => void
  copyRule: (sourcePath: string, target: Agent) => void
  linkRule: (sourcePath: string, target: Agent) => void
  comparePair: (leftPath: string, rightPath: string) => void
  tryStarter: (starterName?: string) => void
  openProfile: (id: number) => void
  openPersonal: () => void
  snapshot: () => void
  showTool: (agent: Agent) => void
  hideTool: (agent: Agent) => void
  reveal: (path: string) => void
  exportSetup: () => void
  importSetup: () => void
  busy: boolean
}) {
  const [coverageMode, setCoverageMode] = useState<'gaps' | 'all'>('gaps')
  const [coverageOpen, setCoverageOpen] = useState(false)

  const { files, alerts, active_style, destinations, mcps, dotfiles } = data.inventory
  const present = Object.entries(files).filter(([, v]) => v.text !== null)
  const problems = present.filter(([, v]) => v.warning)
  const display = (p: string) => short(p, data, scope)
  const allSkills = present.filter(([, v]) => v.kind === 'skill')
  const allStyles = present.filter(([, v]) => v.kind === 'style')
  const hiddenTools = agents.filter((a) => !visible.includes(a))

  const skillGroupMap = allSkills.reduce(
    (map, [p, v]) => {
      const cur = map.get(v.name)
      if (!cur) {
        map.set(v.name, {
          name: v.name,
          path: p,
          description: v.description,
          readers: [...v.readers],
          copies: 1,
        })
      } else {
        for (const r of v.readers) if (!cur.readers.includes(r)) cur.readers.push(r)
        if (!cur.description && v.description) cur.description = v.description
        cur.copies += 1
      }
      return map
    },
    new Map<string, { name: string; path: string; description: string; readers: Agent[]; copies: number }>(),
  )
  const skillGroups = [...skillGroupMap.values()]
  const uniqueMcps = new Set(mcps.map((m) => m.name))

  const perAgent = visible.map((a) => {
    const mine = present.filter(([, v]) => v.readers.includes(a))
    const texts = mine.filter(([, v]) => v.kind === 'instruction')
    const skills = mine
      .filter(([, v]) => v.kind === 'skill')
      .sort(
        (x, y) =>
          (skillGroupMap.get(x[1].name)?.readers.length ?? x[1].readers.length) -
            (skillGroupMap.get(y[1].name)?.readers.length ?? y[1].readers.length) ||
          x[1].name.localeCompare(y[1].name),
      )
    const agentMcps = mcps.filter((m) => m.agent === a && m.enabled)
    const also = data.personal.filter((p) => p.readers.includes(a))
    const rules = also.filter((p) => p.kind === 'instruction')
    const more = also.filter((p) => p.kind === 'skill').length
    const personalTokens = rules.reduce((n, r) => n + r.tokens, 0)
    const bad = mine.filter(([, v]) => v.warning).length
    const last = Math.max(0, ...mine.map(([, v]) => v.modified))
    const analyzed = texts.map(([p, v]) => ({ path: p, item: v, info: analyze(v.text) }))
    const totalLines = analyzed.reduce((n, x) => n + x.info.lines, 0)
    const totalTokens = analyzed.reduce((n, x) => n + x.info.tokens, 0)
    const sections = [...new Set(analyzed.flatMap((x) => x.info.sections))].slice(0, 4)
    const excerpt = analyzed.find((x) => x.info.excerpt)?.info.excerpt ?? ''
    const primary = analyzed[0]?.path ?? destinations[a]
    const triggers =
      a === 'Antigravity'
        ? texts.reduce(
            (acc, [, v]) => {
              const t = ruleTrigger(v.text)
              if (t) acc[t] = (acc[t] ?? 0) + 1
              return acc
            },
            {} as Record<string, number>,
          )
        : {}
    const override = a === 'Codex' && texts.some(([, v]) => v.name === 'AGENTS.override.md')
    const scopedCopilot =
      a === 'Copilot' ? texts.filter(([, v]) => v.name.endsWith('.instructions.md')).length : 0
    const cursorRules =
      a === 'Cursor' ? texts.filter(([, v]) => v.name.endsWith('.mdc')).length : 0
    return {
      agent: a,
      mine,
      texts,
      analyzed,
      skills,
      agentMcps,
      also,
      rules,
      more,
      personalTokens,
      bad,
      last,
      totalLines,
      totalTokens,
      sections,
      excerpt,
      primary,
      triggers,
      override,
      scopedCopilot,
      cursorRules,
    }
  })

  // Primary instruction sources available to link/copy from when another harness has no instructions yet.
  const copySources: { agent: Agent; path: string; item: Item }[] = []
  const seenSourcePaths = new Set<string>()
  for (const row of perAgent) {
    const dest = destinations[row.agent]
    const candidate = (
      dest && files[dest]?.text?.trim() ? [dest, files[dest]] : row.texts.find(([, v]) => v.text?.trim())
    ) as [string, Item] | undefined
    if (candidate && !seenSourcePaths.has(candidate[0])) {
      seenSourcePaths.add(candidate[0])
      copySources.push({ agent: row.agent, path: candidate[0], item: candidate[1] })
    }
  }

  // Detect independent (non-shared) instruction drift between two visible harnesses.
  const independentSources = copySources.filter(
    (src) => !copySources.some((other) => other.path !== src.path && src.item.imported_by.includes(other.path)),
  )
  const driftPair =
    independentSources.length >= 2 &&
    (independentSources[0].item.text ?? '').trim() !== (independentSources[1].item.text ?? '').trim()
      ? ([independentSources[0], independentSources[1]] as const)
      : null

  const instructedCount = perAgent.filter((r) => r.texts.length > 0).length
  const uninstructed = perAgent.filter((r) => r.texts.length === 0)
  const heavyTools = perAgent.filter((r) => r.totalTokens >= HEAVY_TOKENS)
  const totalUniqueTokens = present
    .filter(([, v]) => v.kind === 'instruction')
    .reduce((n, [, v]) => n + analyze(v.text).tokens, 0)
  const issueCount = problems.length + alerts.length

  const gappedSkills = skillGroups
    .filter((g) => visible.some((a) => !g.readers.includes(a)))
    .sort(
      (a, b) =>
        visible.filter((t) => b.readers.includes(t)).length -
          visible.filter((t) => a.readers.includes(t)).length || a.name.localeCompare(b.name),
    )
  const sharedAllSkills = skillGroups.length - gappedSkills.length
  const activeCoverageMode = gappedSkills.length === 0 ? 'all' : coverageMode
  const coverageRows =
    activeCoverageMode === 'gaps'
      ? gappedSkills
      : [...skillGroups].sort((a, b) => a.name.localeCompare(b.name))
  const visibleCoverage = coverageOpen ? coverageRows : coverageRows.slice(0, 6)

  const selectedProfile = data.workspace.profiles.find((p) => p.id === data.workspace.selected)
  const personalProfiles = data.workspace.personal.filter((p) => !p.archived)
  const showAttention =
    issueCount > 0 ||
    (instructedCount > 0 && uninstructed.length > 0) ||
    heavyTools.length > 0 ||
    !!driftPair
  const disableActions = busy || !!data.workspace.recovery

  return (
    <>
      <div className="hero">
        <div className="hero-copy">
          <div className="bar wrap hero-head">
            <h1>What each tool {data.workspace.draft ? 'would read' : 'reads'}</h1>
            {scope ? (
              <span className="pill">
                <FolderOpen />
                {data.workspace.draft ? (selectedProfile?.name ?? 'Snapshot') : basename(scope)}
              </span>
            ) : (
              <span className={'pill ' + (data.workspace.draft ? 'warm' : 'good-pill')}>
                <span className="dot" />
                {selectedProfile?.name ?? data.workspace.active_name}
                <small>{data.workspace.draft ? 'Draft' : 'Active'}</small>
              </span>
            )}
            {!scope &&
              dotfiles.map((repo) => (
                <button
                  key={repo.root}
                  className="pill git-pill"
                  title={`Dotfiles repo at ${display(repo.root)} · ${repo.tools.join(', ')}${repo.dirty ? ' · uncommitted changes' : ''}`}
                  onClick={() => reveal(repo.root)}
                >
                  <GitBranch />
                  {repo.name}
                  {repo.branch && <small>{repo.branch}</small>}
                  {repo.dirty && <span className="dirty-dot" aria-label="Uncommitted changes" />}
                </button>
              ))}
          </div>
          <div className="summary-strip">
            <button className="stat" onClick={instructionsPage}>
              {instructedCount} of {visible.length} tools instructed
            </button>
            <span className="sep">·</span>
            <button className="stat" onClick={skillsPage}>
              {plural(skillGroups.length, 'skill')}
              {skillGroups.length > 0 && (
                <small>
                  {' '}
                  ({sharedAllSkills === skillGroups.length ? 'all shared' : `${sharedAllSkills} in all`})
                </small>
              )}
            </button>
            {uniqueMcps.size > 0 && (
              <>
                <span className="sep">·</span>
                <button className="stat" onClick={mcpPage}>
                  {plural(uniqueMcps.size, 'MCP')}
                </button>
              </>
            )}
            {totalUniqueTokens > 0 && (
              <>
                <span className="sep">·</span>
                <span className="stat-text" title="Estimated tokens across unique standing instruction files">
                  {formatTokens(totalUniqueTokens)} always-on
                </span>
              </>
            )}
            {allStyles.length > 0 && (
              <>
                <span className="sep">·</span>
                <button className="stat" onClick={stylesPage}>
                  {plural(allStyles.length, 'style')}
                </button>
              </>
            )}
            {issueCount > 0 && (
              <>
                <span className="sep">·</span>
                <button
                  className="stat warn"
                  onClick={() => document.getElementById('needs-a-look')?.scrollIntoView({ behavior: 'smooth' })}
                >
                  <AlertCircle />
                  {plural(issueCount, 'issue')}
                </button>
              </>
            )}
          </div>
        </div>
        <div className="hero-actions bar">
          {hiddenTools.length > 0 && (
            <Menu
              className="secondary"
              label={
                <>
                  <Plus /> Add tool
                </>
              }
            >
              {hiddenTools.map((a) => (
                <button key={a} onClick={() => showTool(a)}>
                  <Worker agent={a} size={16} />
                  {a}
                </button>
              ))}
            </Menu>
          )}
          {!scope && !data.workspace.draft && (
            <button className="secondary" disabled={disableActions} onClick={() => tryStarter()}>
              <Sparkles />
              Templates
            </button>
          )}
          {!scope && (
            <Menu className="secondary" title="Setup backup and transfer" label={<Ellipsis />}>
              <button disabled={disableActions} onClick={exportSetup}>
                <Download /> Export setup…
              </button>
              <button disabled={disableActions} onClick={importSetup}>
                <Upload /> Import setup…
              </button>
            </Menu>
          )}
          {scope && !data.workspace.draft && (
            <button className="secondary" disabled={disableActions} onClick={snapshot}>
              <Layers />
              Save snapshot…
            </button>
          )}
        </div>
      </div>

      <div className="stalls" data-count={visible.length}>
        {perAgent.map(
          ({
            agent: a,
            texts,
            analyzed,
            skills,
            agentMcps,
            also,
            rules,
            more,
            bad,
            last,
            totalLines,
            totalTokens,
            sections,
            excerpt,
            primary,
            triggers,
            override,
            scopedCopilot,
            cursorRules,
          }) => {
            const dest = destinations[a]
            const canWrite = Boolean(files[dest] && !files[dest].locked)
            const triggerParts = Object.entries(triggers).map(([k, n]) => `${n} ${k.replaceAll('_', ' ')}`)
            const isEmptyTool = !texts.length && !skills.length && !agentMcps.length && visible.length > 1
            return (
              <section key={a} className={'stall c' + agents.indexOf(a)} data-agent={a} aria-label={a}>
                <div className="bar stallhead-wrap">
                  <button className="stallhead grow" onClick={() => list(a)}>
                    <Worker agent={a} size={30} />
                    <b>{a}</b>
                    <i />
                    {totalTokens > 0 ? (
                      <small
                        className={'metric ' + (totalTokens >= HEAVY_TOKENS ? 'warn' : '')}
                        title={
                          `${plural(texts.length, 'file')} · ${plural(totalLines, 'line')} · ${formatTokens(totalTokens)} loaded each session` +
                          (totalTokens >= HEAVY_TOKENS
                            ? ' · Large standing instructions can reduce adherence'
                            : '')
                        }
                      >
                        {formatTokens(totalTokens)}
                      </small>
                    ) : (
                      <small className="metric dim">No rules</small>
                    )}
                    {bad > 0 && (
                      <small className="warn">
                        <AlertCircle /> {bad}
                      </small>
                    )}
                    <small className="stall-time">{last ? when(last) : ''}</small>
                    <ArrowRight />
                  </button>
                  {isEmptyTool && (
                    <Menu className="quiet stall-more" title={'Options for ' + a} label={<Ellipsis />}>
                      <button onClick={() => hideTool(a)}>Hide {a}</button>
                    </Menu>
                  )}
                </div>

                <div className="stall-body">
                  {analyzed.slice(0, 3).map(({ path: p, item: v, info }) => (
                    <button key={p} className="line" title={p} onClick={() => open(p)}>
                      <b className="cut">{v.name}</b>
                      <small className="cut">
                        {a === 'Claude Code' && v.imported_by.length
                          ? 'through ' + basename(v.imported_by[0])
                          : display(v.path)}
                      </small>
                      <i />
                      {v.readers.length > 1 && <small className="tag">Shared</small>}
                      {info.lines > 0 && <small className="lines-badge">{info.lines}L</small>}
                      {v.warning && <AlertCircle className="warn" />}
                      {v.readers.length > 1 && <Readers list={v.readers.filter((r) => r !== a)} />}
                    </button>
                  ))}
                  {texts.length > 3 && (
                    <button className="line" onClick={() => list(a)}>
                      <small>and {texts.length - 3} more instruction files</small>
                    </button>
                  )}

                  {texts.length > 0 && (sections.length > 0 || excerpt) && (
                    <button
                      className="stall-preview"
                      title="Open primary instructions"
                      onClick={() => open(primary)}
                    >
                      {sections.length > 0 ? (
                        <span className="section-pills">
                          {sections.map((s) => (
                            <span key={s} className="section-pill cut">
                              # {s}
                            </span>
                          ))}
                        </span>
                      ) : (
                        <small className="excerpt cut">“{excerpt}”</small>
                      )}
                    </button>
                  )}

                  {!texts.length && canWrite && (
                    <div className="empty-instructions">
                      <button className="line" onClick={() => write(a)}>
                        <Plus />
                        <small>No instructions yet. Write the first one.</small>
                      </button>
                      {copySources.length === 1 && (
                        <div className="bar wrap empty-actions">
                          {!data.workspace.draft && (
                            <button
                              className="line quiet copy-trigger"
                              disabled={disableActions}
                              title={
                                a === 'Claude Code'
                                  ? `Import ${copySources[0].item.name} so edits stay in sync`
                                  : `Share ${copySources[0].item.name} by link so edits stay in sync`
                              }
                              onClick={() => linkRule(copySources[0].path, a)}
                            >
                              <Link2 />
                              <small>Share {copySources[0].item.name}…</small>
                            </button>
                          )}
                          <button
                            className="line quiet copy-trigger"
                            disabled={disableActions}
                            onClick={() => copyRule(copySources[0].path, a)}
                          >
                            <Copy />
                            <small>Copy independently…</small>
                          </button>
                        </div>
                      )}
                      {copySources.length > 1 && (
                        <div className="bar wrap empty-actions">
                          {!data.workspace.draft && (
                            <Menu
                              className="line quiet copy-trigger"
                              label={
                                <>
                                  <Link2 />
                                  <small>Share from another tool…</small>
                                </>
                              }
                            >
                              {copySources.map((src) => (
                                <button
                                  key={src.path}
                                  disabled={disableActions}
                                  onClick={() => linkRule(src.path, a)}
                                >
                                  <Worker agent={src.agent} size={16} />
                                  {src.agent}
                                  <i />
                                  <small>{src.item.name}</small>
                                </button>
                              ))}
                            </Menu>
                          )}
                          <Menu
                            className="line quiet copy-trigger"
                            label={
                              <>
                                <Copy />
                                <small>Copy…</small>
                              </>
                            }
                          >
                            {copySources.map((src) => (
                              <button
                                key={src.path}
                                disabled={disableActions}
                                onClick={() => copyRule(src.path, a)}
                              >
                                <Worker agent={src.agent} size={16} />
                                {src.agent}
                                <i />
                                <small>{src.item.name}</small>
                              </button>
                            ))}
                          </Menu>
                        </div>
                      )}
                    </div>
                  )}

                  {skills.length > 0 && (
                    <div className="skill-pills" aria-label={a + ' skills'}>
                      {skills.slice(0, 4).map(([p, v]) => {
                        const totalReaders = skillGroupMap.get(v.name)?.readers ?? v.readers
                        const solo = totalReaders.length === 1
                        return (
                          <button
                            key={p}
                            className={'skill-pill' + (solo ? ' solo' : '')}
                            title={
                              v.name +
                              (v.description ? ' — ' + v.description : '') +
                              (solo
                                ? ` (Only in ${a})`
                                : ` (Shared with ${totalReaders.filter((r) => r !== a).join(', ')})`)
                            }
                            onClick={() => open(p)}
                          >
                            <span className="cut">{v.name}</span>
                          </button>
                        )
                      })}
                      {skills.length > 4 && (
                        <button className="skill-pill more" onClick={() => list(a, true)}>
                          +{skills.length - 4}
                        </button>
                      )}
                    </div>
                  )}
                </div>

                <div className="line foot">
                  <button className="quiet" disabled={!skills.length} onClick={() => list(a, true)}>
                    {plural(skills.length, 'skill')}
                  </button>
                  {agentMcps.length > 0 && (
                    <button className="quiet" onClick={mcpPage}>
                      <Plug />
                      {plural(agentMcps.length, 'MCP')}
                    </button>
                  )}
                  <i />
                  {a === 'Claude Code' && (
                    <button
                      className="quiet cut"
                      title="Manage output styles (switch with /output-style in Claude Code)"
                      onClick={stylesPage}
                    >
                      <WandSparkles /> {active_style ?? 'Default'} style
                    </button>
                  )}
                  {override && <small className="tag">Override active</small>}
                  {a === 'Cursor' && cursorRules > 0 && (
                    <small className="cut">{plural(cursorRules, 'MDC rule')}</small>
                  )}
                  {a === 'Antigravity' && triggerParts.length > 0 && (
                    <small className="cut">{triggerParts.join(' · ')}</small>
                  )}
                  {a === 'Copilot' && scopedCopilot > 0 && (
                    <small className="cut">{plural(scopedCopilot, 'scoped rule')}</small>
                  )}
                  {a !== 'Claude Code' &&
                    !override &&
                    cursorRules === 0 &&
                    triggerParts.length === 0 &&
                    scopedCopilot === 0 &&
                    !texts.length &&
                    dest && <small className="cut">{display(dest)}</small>}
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
          },
        )}
      </div>

      {skillGroups.length > 0 && (
        <section className="panel-card coverage" aria-label="Skill coverage">
          <div className="bar wrap panel-head">
            <div className="bar">
              <h3>Skill coverage across tools</h3>
              <small>
                {gappedSkills.length === 0
                  ? `All ${skillGroups.length} shared`
                  : `${sharedAllSkills} in all · ${gappedSkills.length} with gaps`}
              </small>
            </div>
            <i />
            {gappedSkills.length > 0 && (
              <div className="seg" role="group" aria-label="Skill coverage filter">
                <button
                  aria-pressed={activeCoverageMode === 'gaps'}
                  onClick={() => {
                    setCoverageMode('gaps')
                    setCoverageOpen(false)
                  }}
                >
                  Gaps ({gappedSkills.length})
                </button>
                <button
                  aria-pressed={activeCoverageMode === 'all'}
                  onClick={() => {
                    setCoverageMode('all')
                    setCoverageOpen(false)
                  }}
                >
                  All ({skillGroups.length})
                </button>
              </div>
            )}
            <button className="quiet" onClick={skillsPage}>
              All skills <ArrowRight />
            </button>
          </div>

          <div className="cov-grid" style={{ ['--cols' as string]: visible.length }}>
            <div className="cov-row cov-head">
              <small>Skill</small>
              {visible.map((a) => (
                <button
                  key={a}
                  className="cov-col-head"
                  title={`View ${a} skills`}
                  onClick={() => list(a, true)}
                >
                  <Worker agent={a} size={16} />
                </button>
              ))}
            </div>
            {visibleCoverage.map((g) => (
              <div key={g.name} className="cov-row">
                <button className="cov-name" onClick={() => open(g.path)} title={g.path}>
                  <b className="cut">{g.name}</b>
                  {g.description && <small className="cut">{g.description}</small>}
                </button>
                {visible.map((a) => {
                  const has = g.readers.includes(a)
                  return has ? (
                    <button
                      key={a}
                      className={'cov-cell has c' + agents.indexOf(a)}
                      title={`${a} reads ${g.name}`}
                      aria-label={`${a} reads ${g.name}`}
                      onClick={() => open(g.path)}
                    >
                      <Check />
                    </button>
                  ) : (
                    <button
                      key={a}
                      className={'cov-cell missing c' + agents.indexOf(a)}
                      disabled={disableActions}
                      title={`Copy ${g.name} to ${a}`}
                      aria-label={`Copy ${g.name} to ${a}`}
                      onClick={() => copySkill(g.path, a)}
                    >
                      <Plus />
                    </button>
                  )
                })}
              </div>
            ))}
          </div>

          {coverageRows.length > 6 && (
            <div className="bar panel-foot">
              <button className="quiet" onClick={() => setCoverageOpen(!coverageOpen)}>
                {coverageOpen ? 'Show fewer' : `Show all ${coverageRows.length} skills`}
              </button>
            </div>
          )}
        </section>
      )}

      <div className={'deck' + (showAttention ? '' : ' single')}>
        {showAttention && (
          <section id="needs-a-look" className="panel-card">
            <div className="bar panel-head">
              <h3>Needs a look</h3>
              <i />
              {issueCount > 0 && <small className="warn">{plural(issueCount, 'warning')}</small>}
            </div>
            <div className="attention-list">
              {problems.map(([p, v]) => (
                <div className="attention-item" key={p}>
                  <AlertCircle className="warn" />
                  <button className="attention-copy" onClick={() => open(p)}>
                    <b>{v.name}</b>
                    <small>{v.warning}</small>
                  </button>
                  <button className="quiet compact-btn" onClick={() => open(p)}>
                    Open
                  </button>
                </div>
              ))}
              {alerts.map((text) => (
                <div className="attention-item" key={text}>
                  <AlertCircle className="warn" />
                  <small className="attention-text">{text.replaceAll(data.home, '~')}</small>
                </div>
              ))}
              {heavyTools.map((r) => (
                <div className="attention-item" key={'heavy-' + r.agent}>
                  <Worker agent={r.agent} size={16} />
                  <button className="attention-copy" onClick={() => open(r.primary)}>
                    <b>{r.agent}</b>
                    <small>
                      Standing instructions are {formatTokens(r.totalTokens)} — consider moving workflows into
                      skills
                    </small>
                  </button>
                </div>
              ))}
              {driftPair && (
                <div className="attention-item">
                  <GitCompareArrows className="muted" />
                  <div className="attention-text">
                    <b>
                      {driftPair[0].agent} and {driftPair[1].agent} have separate instructions
                    </b>
                    <small>
                      {driftPair[0].item.name} and {driftPair[1].item.name} are not linked and have drifted.
                    </small>
                  </div>
                  <button
                    className="secondary compact-btn"
                    onClick={() => comparePair(driftPair[0].path, driftPair[1].path)}
                  >
                    Compare
                  </button>
                </div>
              )}
              {instructedCount > 0 && uninstructed.length > 0 && copySources.length > 0 && (
                <div className="attention-item">
                  <Link2 className="muted" />
                  <div className="attention-text">
                    <b>
                      {uninstructed.map((r) => r.agent).join(' and ')}{' '}
                      {uninstructed.length === 1 ? 'has' : 'have'} no instructions yet
                    </b>
                    <small>
                      Share {copySources[0].item.name} so edits stay in sync, or write a dedicated rule below.
                    </small>
                  </div>
                  {uninstructed.length === 1 ? (
                    <button
                      className="secondary compact-btn"
                      disabled={disableActions}
                      onClick={() =>
                        data.workspace.draft
                          ? copyRule(copySources[0].path, uninstructed[0].agent)
                          : linkRule(copySources[0].path, uninstructed[0].agent)
                      }
                    >
                      {data.workspace.draft ? 'Copy…' : 'Share…'}
                    </button>
                  ) : (
                    <Menu
                      className="secondary compact-btn"
                      label={data.workspace.draft ? 'Copy…' : 'Share…'}
                    >
                      {uninstructed.map((r) => (
                        <button
                          key={r.agent}
                          disabled={disableActions}
                          onClick={() =>
                            data.workspace.draft
                              ? copyRule(copySources[0].path, r.agent)
                              : linkRule(copySources[0].path, r.agent)
                          }
                        >
                          <Worker agent={r.agent} size={16} />
                          {data.workspace.draft ? 'Copy to ' : 'Share with '}
                          {r.agent}
                        </button>
                      ))}
                    </Menu>
                  )}
                </div>
              )}
            </div>
          </section>
        )}

        {!scope ? (
          personalProfiles.length === 1 && !data.workspace.draft ? (
            <section className="panel-card" aria-label="Workflow templates">
              <div className="bar panel-head">
                <h3>Try a workflow profile</h3>
                <i />
                <button className="quiet" disabled={disableActions} onClick={() => tryStarter()}>
                  All {catalog.profiles.length} <ArrowRight />
                </button>
              </div>
              <p className="panel-sub">
                Opens as a separate draft — <b>{data.workspace.active_name}</b> stays untouched.
              </p>
              <div className="starter-grid">
                {featuredStarters.map((s) => (
                  <button
                    key={s.name}
                    className="starter-tile"
                    disabled={disableActions}
                    onClick={() => tryStarter(s.name)}
                  >
                    <div className="bar">
                      <b className="cut">{s.name}</b>
                      <i />
                      <small>{plural(s.skills.length, 'skill')}</small>
                    </div>
                    <small className="tile-desc">{s.summary}</small>
                  </button>
                ))}
              </div>
            </section>
          ) : (
            <section className="panel-card" aria-label="Your profiles">
              <div className="bar panel-head">
                <h3>Your profiles</h3>
                <i />
                <button className="quiet" disabled={disableActions} onClick={() => tryStarter()}>
                  Browse {catalog.profiles.length} templates <ArrowRight />
                </button>
              </div>
              <div className="rows">
                {personalProfiles.map((p) => {
                  const isLive = p.id === data.workspace.active
                  const isHere = p.id === data.workspace.selected
                  return (
                    <button
                      key={p.id}
                      className={'row bar profile-row' + (isHere ? ' on' : '')}
                      onClick={() => openProfile(p.id)}
                    >
                      <span className="letter">{p.name[0]}</span>
                      <b className="cut">{p.name}</b>
                      <i />
                      {isLive && <small className="live">Active</small>}
                      {!isLive && isHere && <small className="tag">Viewing</small>}
                      <ArrowRight />
                    </button>
                  )
                })}
              </div>
            </section>
          )
        ) : (
          <section className="panel-card" aria-label="Effective context">
            <div className="bar panel-head">
              <h3>Effective context per tool</h3>
              <i />
              <button className="quiet" onClick={openPersonal}>
                Open {data.workspace.active_name} <ArrowRight />
              </button>
            </div>
            <p className="panel-sub">
              Combined load order for this repository: personal <b>{data.workspace.active_name}</b> rules +
              project files.
            </p>
            <div className="effective-list">
              {perAgent.map((r) => {
                const combined = r.personalTokens + r.totalTokens
                return (
                  <div key={r.agent} className="effective-row bar wrap">
                    <Worker agent={r.agent} size={16} />
                    <b>{r.agent}</b>
                    <small className="cut">
                      {r.rules.length
                        ? `${r.rules.map((x) => x.name).join(', ')} (${formatTokens(r.personalTokens)})`
                        : 'No personal rules'}
                      {' → '}
                      {r.texts.length
                        ? `${r.texts.map(([, v]) => v.name).join(', ')} (${formatTokens(r.totalTokens)})`
                        : 'No project rules'}
                    </small>
                    <i />
                    {combined > 0 && <small className="metric">{formatTokens(combined)}</small>}
                  </div>
                )
              })}
            </div>
          </section>
        )}
      </div>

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
