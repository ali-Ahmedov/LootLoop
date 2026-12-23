import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import "./App.css";
import {
  emptyProject,
  nextId,
  type ExactSummary,
  type Outcome,
  type Project,
  type SelectionConfig,
  type SimulationResult,
} from "./model";
import {
  errorText,
  parseExactEnvelope,
  parseProjectJson,
  parseSimulationEnvelope,
  projectFormIssues,
  validateRunInputs,
} from "./project";

type SectionId = "projects" | "tables" | "simulate" | "assertions" | "compare";

interface Section {
  id: SectionId;
  label: string;
  heading: string;
  emptyTitle: string;
  emptyText: string;
}

const SECTIONS: Section[] = [
  {
    id: "projects",
    label: "Projects",
    heading: "Projects",
    emptyTitle: "No project loaded",
    emptyText: "Create or open a game project to start designing loot systems.",
  },
  {
    id: "tables",
    label: "Tables",
    heading: "Loot tables",
    emptyTitle: "No loot table selected",
    emptyText: "Load a project, then pick a reward source to edit its table.",
  },
  {
    id: "simulate",
    label: "Simulate",
    heading: "Simulation",
    emptyTitle: "Nothing to simulate yet",
    emptyText: "Load a project, then run exact calculations or a seeded simulation.",
  },
  {
    id: "assertions",
    label: "Assertions",
    heading: "Balance assertions",
    emptyTitle: "No assertions yet",
    emptyText: "Define balance targets and evaluate them against exact probabilities.",
  },
  {
    id: "compare",
    label: "Compare",
    heading: "Compare configurations",
    emptyTitle: "Nothing to compare yet",
    emptyText: "Load two configurations to see probability and quantity changes.",
  },
];

interface Notice {
  kind: "info" | "error";
  text: string;
}

function App() {
  const [activeId, setActiveId] = useState<SectionId>("projects");
  const [notice, setNotice] = useState<Notice | null>(null);
  const [project, setProject] = useState<Project | null>(null);
  const [activeTableId, setActiveTableId] = useState<string | null>(null);
  const [categoryName, setCategoryName] = useState("");
  const [itemName, setItemName] = useState("");
  const [itemCategoryId, setItemCategoryId] = useState("");
  const [tableName, setTableName] = useState("");
  const [variableName, setVariableName] = useState("");
  const [variableKind, setVariableKind] = useState<"numeric" | "tag">("numeric");
  const [variableValue, setVariableValue] = useState("");
  const [sourceName, setSourceName] = useState("");
  const [sourceTableId, setSourceTableId] = useState("");
  const [simSourceId, setSimSourceId] = useState("");
  const [seedText, setSeedText] = useState("42");
  const [iterationsText, setIterationsText] = useState("1000");
  const [running, setRunning] = useState(false);
  const [simResult, setSimResult] = useState<SimulationResult | null>(null);
  const [exactResult, setExactResult] = useState<ExactSummary | null>(null);
  const [runLabel, setRunLabel] = useState<string | null>(null);
  const projectRef = useRef<Project | null>(null);

  useEffect(() => {
    projectRef.current = project;
  }, [project]);

  useEffect(() => {
    setSimResult(null);
    setExactResult(null);
    setRunLabel(null);
  }, [project]);
  const active = SECTIONS.find((section) => section.id === activeId)!;
  const activeTable = project?.reward_tables.find((t) => t.id === activeTableId) ?? null;
  const simSource =
    project?.reward_sources.find((s) => s.id === simSourceId) ?? project?.reward_sources[0];
  const formIssues = project === null ? [] : projectFormIssues(project);

  const showError = (text: string) => setNotice({ kind: "error", text });
  const showInfo = (text: string) => setNotice({ kind: "info", text });

  function readName(value: string, label: string): string | null {
    const name = value.trim();
    if (name === "") {
      showError(`${label} name must not be empty.`);
      return null;
    }
    return name;
  }

  function numberValue(raw: string, label: string): number {
    const value = Number(raw);
    if (raw.trim() === "" || !Number.isFinite(value)) {
      showError(`Invalid ${label} value.`);
      return 0;
    }
    return value;
  }

  async function runSimulation() {
    if (project === null) return;
    const source = simSource;
    if (!source) {
      showError("Add a reward source first.");
      return;
    }
    const validated = validateRunInputs(seedText, iterationsText);
    if (!validated.ok) {
      showError(validated.error);
      return;
    }
    const { seed, iterations } = validated;
    const snapshot = project;
    setRunning(true);
    try {
      const exactRaw = await invoke<unknown>("exact_summary_command", {
        project: snapshot,
        sourceId: source.id,
      });
      const simRaw = await invoke<unknown>("run_simulation_command", {
        project: snapshot,
        request: { source_id: source.id, seed, iterations },
      });
      if (projectRef.current !== snapshot) {
        showError("Project changed during the run — results discarded.");
        return;
      }
      const exact = parseExactEnvelope(exactRaw);
      if (!exact.ok) {
        showError(`Invalid exact response: ${exact.error}`);
        return;
      }
      const simulation = parseSimulationEnvelope(simRaw);
      if (!simulation.ok) {
        showError(`Invalid simulation response: ${simulation.error}`);
        return;
      }
      setExactResult(exact.data);
      setSimResult(simulation.data);
      setRunLabel(source.name);
      showInfo(`Simulation complete: ${iterations} attempts (estimates).`);
    } catch (error) {
      showError(errorText(error));
    } finally {
      setRunning(false);
    }
  }

  function resetDrafts() {
    setCategoryName("");
    setItemName("");
    setItemCategoryId("");
    setTableName("");
    setVariableName("");
    setVariableValue("");
    setSourceName("");
    setSourceTableId("");
  }

  function createProject() {
    setProject(emptyProject());
    setActiveTableId(null);
    resetDrafts();
    showInfo("Project created locally. Export JSON to save a copy.");
  }

  function sectionAction() {
    if (activeId === "projects" && project === null) {
      createProject();
      return;
    }
    if (project === null) {
      showError("No project is loaded yet.");
      return;
    }
    showInfo("This arrives in the next editor step.");
  }

  function addCategory() {
    if (project === null) return;
    const name = readName(categoryName, "Category");
    if (name === null) return;
    const id = nextId(
      "cat",
      project.categories.map((c) => c.id),
    );
    setProject({ ...project, categories: [...project.categories, { id, name }] });
    setCategoryName("");
  }

  function removeCategory(categoryId: string) {
    if (project === null) return;
    setProject({
      ...project,
      categories: project.categories.filter((c) => c.id !== categoryId),
      items: project.items.map((i) =>
        i.category_id === categoryId ? { id: i.id, name: i.name } : i,
      ),
    });
    if (itemCategoryId === categoryId) setItemCategoryId("");
  }

  function addItem() {
    if (project === null) return;
    const name = readName(itemName, "Item");
    if (name === null) return;
    const id = nextId(
      "item",
      project.items.map((i) => i.id),
    );
    setProject({
      ...project,
      items: [
        ...project.items,
        ...(itemCategoryId === "" ? [{ id, name }] : [{ id, name, category_id: itemCategoryId }]),
      ],
    });
    setItemName("");
  }

  function addVariable() {
    if (project === null) return;
    const name = readName(variableName, "Variable");
    if (name === null) return;
    const id = nextId(
      "var",
      project.variables.map((v) => v.id),
    );
    if (variableKind === "numeric") {
      const numeric = Number(variableValue);
      if (variableValue.trim() === "" || !Number.isFinite(numeric)) {
        showError("Invalid numeric variable value.");
        return;
      }
    }
    const value =
      variableKind === "numeric"
        ? { kind: "numeric" as const, value: Number(variableValue) }
        : { kind: "tag" as const, value: variableValue };
    setProject({ ...project, variables: [...project.variables, { id, name, value }] });
    setVariableName("");
    setVariableValue("");
  }

  function addSource() {
    if (project === null) return;
    const name = readName(sourceName, "Reward source");
    if (name === null) return;
    if (sourceTableId === "") {
      showError("Choose a reward table for the source.");
      return;
    }
    const id = nextId(
      "source",
      project.reward_sources.map((s) => s.id),
    );
    setProject({
      ...project,
      reward_sources: [...project.reward_sources, { id, name, table_id: sourceTableId }],
    });
    setSourceName("");
  }

  function addTable() {
    if (project === null) return;
    const name = readName(tableName, "Table");
    if (name === null) return;
    const id = nextId(
      "table",
      project.reward_tables.map((t) => t.id),
    );
    setProject({
      ...project,
      reward_tables: [
        ...project.reward_tables,
        { id, name, selection: { mechanic: "weighted_single" }, outcomes: [] },
      ],
    });
    setActiveTableId(id);
    setTableName("");
    setSourceTableId((current) => (current === "" ? id : current));
  }

  function deleteActiveTable() {
    if (project === null || activeTable === null) return;
    if (project.reward_sources.some((s) => s.table_id === activeTable.id)) {
      showError("A reward source still references this table. Remove the source first.");
      return;
    }
    setProject({
      ...project,
      reward_tables: project.reward_tables.filter((t) => t.id !== activeTable.id),
    });
    setActiveTableId(null);
    if (sourceTableId === activeTable.id) setSourceTableId("");
  }

  function updateActiveTable(patch: Partial<Project["reward_tables"][number]>) {
    if (project === null || activeTable === null) return;
    setProject({
      ...project,
      reward_tables: project.reward_tables.map((t) =>
        t.id === activeTable.id ? { ...t, ...patch } : t,
      ),
    });
  }

  function setSelection(selection: SelectionConfig) {
    updateActiveTable({ selection });
  }

  function addOutcome() {
    if (project === null || activeTable === null) return;
    if (project.items.length === 0) {
      showError("Add an item before adding outcomes.");
      return;
    }
    const id = nextId(
      "outcome",
      activeTable.outcomes.map((o) => o.id),
    );
    const outcome: Outcome = {
      id,
      item_id: project.items[0].id,
      weight: 1,
      quantity: { min: 1, max: 1 },
      enabled: true,
    };
    updateActiveTable({ outcomes: [...activeTable.outcomes, outcome] });
  }

  function updateOutcome(outcomeId: string, patch: Partial<Outcome>) {
    if (activeTable === null) return;
    updateActiveTable({
      outcomes: activeTable.outcomes.map((o) => (o.id === outcomeId ? { ...o, ...patch } : o)),
    });
  }

  function exportProject() {
    if (project === null) return;
    const blob = new Blob([JSON.stringify(project, null, 2) + "\n"], {
      type: "application/json",
    });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = `${project.id}.json`;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    showInfo("Project JSON exported.");
  }

  async function importProject(file: File) {
    const hasWork =
      project !== null &&
      (project.items.length > 0 ||
        project.reward_tables.length > 0 ||
        project.categories.length > 0 ||
        project.reward_sources.length > 0 ||
        project.variables.length > 0 ||
        project.name !== "Untitled project");
    if (hasWork && !window.confirm("Importing will replace the current project. Continue?")) {
      return;
    }
    const result = parseProjectJson(await file.text());
    if (!result.ok) {
      showError(`Could not import that file: ${result.error}`);
      return;
    }
    setProject(result.project);
    setActiveTableId(result.project.reward_tables[0]?.id ?? null);
    resetDrafts();
    const issues = projectFormIssues(result.project);
    if (issues.length > 0) {
      showError(`Project imported with ${issues.length} issue(s). First: ${issues[0]}`);
    } else {
      showInfo("Project imported.");
    }
  }

  function renderFormIssues() {
    if (formIssues.length === 0) return null;
    return (
      <div className="form-issues" role="alert">
        <strong>Fix before simulation:</strong>
        <ul>
          {formIssues.map((text) => (
            <li key={text}>{text}</li>
          ))}
        </ul>
      </div>
    );
  }

  function renderSimulate() {
    if (project === null) return null;
    const percent = (v: number | null) => (v === null ? "unsupported" : `${(v * 100).toFixed(1)}%`);
    const quantity = (v: number | null) => (v === null ? "unsupported" : v.toFixed(4));
    return (
      <div>
        {renderFormIssues()}
        {project.reward_sources.length === 0 ? (
          <p className="muted">Add a reward source in Projects first.</p>
        ) : (
          <div className="editor-form">
            <label>
              Reward source
              <select
                disabled={running}
                value={simSource?.id ?? ""}
                onChange={(e) => {
                  setSimSourceId(e.target.value);
                  setSimResult(null);
                  setExactResult(null);
                }}
              >
                {project.reward_sources.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Seed
              <input
                disabled={running}
                value={seedText}
                onChange={(e) => setSeedText(e.target.value)}
              />
            </label>
            <label>
              Iterations
              <input
                disabled={running}
                value={iterationsText}
                onChange={(e) => setIterationsText(e.target.value)}
              />
            </label>
            <button type="button" disabled={running} onClick={() => void runSimulation()}>
              {running ? "Running…" : "Run simulation"}
            </button>
          </div>
        )}
        {simResult !== null && (
          <div>
            <h2>Simulation estimates</h2>
            <p className="muted">
              Seed {simResult.seed} · {simResult.iterations} iterations · {simResult.total_grants}{" "}
              grants. Frequencies are estimates, not exact probabilities.
            </p>
            {runLabel !== null && (
              <p className="muted">Source: {runLabel} (snapshot at run time)</p>
            )}
            <h3>Outcomes</h3>
            <ul className="list">
              {simResult.outcomes.map((o) => (
                <li key={o.outcome_id}>
                  {o.outcome_id} ({o.item_id}) — {percent(o.observed_probability)}, expected{" "}
                  {o.observed_expected_quantity.toFixed(4)} per attempt
                </li>
              ))}
            </ul>
            <h3>Items</h3>
            <ul className="list">
              {simResult.items.map((i) => (
                <li key={i.item_id}>
                  {i.item_id} — {percent(i.observed_probability)}, expected{" "}
                  {i.observed_expected_quantity.toFixed(4)} per attempt
                </li>
              ))}
            </ul>
          </div>
        )}
        {exactResult !== null && (
          <div>
            <h2>Exact probabilities</h2>
            <p className="muted">Analytical values, shown separately from estimates.</p>
            <ul className="list">
              {exactResult.outcomes.map((o) => (
                <li key={o.outcome_id}>
                  {o.outcome_id} — {percent(o.probability)}, expected{" "}
                  {quantity(o.expected_quantity)} per attempt
                </li>
              ))}
            </ul>
            <ul className="list">
              {exactResult.items.map((i) => (
                <li key={i.item_id}>
                  {i.item_id} — {percent(i.probability)}, expected {quantity(i.expected_quantity)}{" "}
                  per attempt
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    );
  }

  function renderProjects() {
    if (project === null) return null;
    return (
      <div>
        {renderFormIssues()}
        <div className="field">
          <label htmlFor="project-name">Project name</label>
          <input
            id="project-name"
            value={project.name}
            onChange={(e) => setProject({ ...project, name: e.target.value })}
          />
        </div>
        <div className="editor-actions">
          <button type="button" onClick={exportProject}>
            Export JSON
          </button>
          <label className="import-label">
            Import JSON
            <input
              type="file"
              accept=".json,application/json"
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file) void importProject(file);
                e.target.value = "";
              }}
            />
          </label>
        </div>
        <h2>Categories</h2>
        {project.categories.length === 0 ? (
          <p className="muted">No categories yet.</p>
        ) : (
          project.categories.map((category) => (
            <div className="outcome-row" key={category.id}>
              <input
                aria-label={`Category ${category.id} name`}
                value={category.name}
                onChange={(e) =>
                  setProject({
                    ...project,
                    categories: project.categories.map((c) =>
                      c.id === category.id ? { ...c, name: e.target.value } : c,
                    ),
                  })
                }
              />
              <button type="button" onClick={() => removeCategory(category.id)}>
                Remove
              </button>
            </div>
          ))
        )}
        <div className="editor-form">
          <label>
            New category name
            <input value={categoryName} onChange={(e) => setCategoryName(e.target.value)} />
          </label>
          <button type="button" onClick={addCategory}>
            Add category
          </button>
        </div>
        <h2>Items</h2>
        {project.items.length === 0 ? (
          <p className="muted">No items yet.</p>
        ) : (
          project.items.map((item) => (
            <div className="outcome-row" key={item.id}>
              <input
                aria-label={`Item ${item.id} name`}
                value={item.name}
                onChange={(e) =>
                  setProject({
                    ...project,
                    items: project.items.map((i) =>
                      i.id === item.id ? { ...i, name: e.target.value } : i,
                    ),
                  })
                }
              />
              <label>
                Category
                <select
                  value={item.category_id ?? ""}
                  onChange={(e) =>
                    setProject({
                      ...project,
                      items: project.items.map((i) => {
                        if (i.id !== item.id) return i;
                        const next = { id: i.id, name: i.name };
                        return e.target.value === ""
                          ? next
                          : { ...next, category_id: e.target.value };
                      }),
                    })
                  }
                >
                  <option value="">None</option>
                  {project.categories.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                onClick={() =>
                  setProject({ ...project, items: project.items.filter((i) => i.id !== item.id) })
                }
              >
                Remove
              </button>
            </div>
          ))
        )}
        <div className="editor-form">
          <label>
            New item name
            <input value={itemName} onChange={(e) => setItemName(e.target.value)} />
          </label>
          <label>
            Category
            <select value={itemCategoryId} onChange={(e) => setItemCategoryId(e.target.value)}>
              <option value="">None</option>
              {project.categories.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
          <button type="button" onClick={addItem}>
            Add item
          </button>
        </div>
        <h2>Variables</h2>
        {project.variables.length === 0 ? (
          <p className="muted">No variables yet.</p>
        ) : (
          <ul className="list">
            {project.variables.map((v) => (
              <li key={v.id}>
                {v.name}:{" "}
                <input
                  aria-label={`Variable ${v.id} value`}
                  value={String(v.value.value)}
                  onChange={(e) => {
                    const raw = e.target.value;
                    const next =
                      v.value.kind === "numeric"
                        ? { kind: "numeric" as const, value: numberValue(raw, "variable value") }
                        : { kind: "tag" as const, value: raw };
                    setProject({
                      ...project,
                      variables: project.variables.map((x) =>
                        x.id === v.id ? { ...x, value: next } : x,
                      ),
                    });
                  }}
                />{" "}
                <button
                  type="button"
                  onClick={() =>
                    setProject({
                      ...project,
                      variables: project.variables.filter((x) => x.id !== v.id),
                    })
                  }
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        )}
        <div className="editor-form">
          <label>
            New variable name
            <input value={variableName} onChange={(e) => setVariableName(e.target.value)} />
          </label>
          <label>
            Kind
            <select
              value={variableKind}
              onChange={(e) => setVariableKind(e.target.value as "numeric" | "tag")}
            >
              <option value="numeric">Numeric</option>
              <option value="tag">Tag</option>
            </select>
          </label>
          <label>
            Value
            <input value={variableValue} onChange={(e) => setVariableValue(e.target.value)} />
          </label>
          <button type="button" onClick={addVariable}>
            Add variable
          </button>
        </div>
        <h2>Reward sources</h2>
        {project.reward_sources.length === 0 ? (
          <p className="muted">No reward sources yet.</p>
        ) : (
          <ul className="list">
            {project.reward_sources.map((s) => (
              <li key={s.id}>
                <input
                  aria-label={`Reward source ${s.id} name`}
                  value={s.name}
                  onChange={(e) =>
                    setProject({
                      ...project,
                      reward_sources: project.reward_sources.map((x) =>
                        x.id === s.id ? { ...x, name: e.target.value } : x,
                      ),
                    })
                  }
                />{" "}
                <select
                  aria-label={`Reward source ${s.id} table`}
                  value={s.table_id}
                  onChange={(e) =>
                    setProject({
                      ...project,
                      reward_sources: project.reward_sources.map((x) =>
                        x.id === s.id ? { ...x, table_id: e.target.value } : x,
                      ),
                    })
                  }
                >
                  {project.reward_tables.map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                    </option>
                  ))}
                </select>{" "}
                <button
                  type="button"
                  onClick={() =>
                    setProject({
                      ...project,
                      reward_sources: project.reward_sources.filter((x) => x.id !== s.id),
                    })
                  }
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        )}
        <div className="editor-form">
          <label>
            New source name
            <input value={sourceName} onChange={(e) => setSourceName(e.target.value)} />
          </label>
          <label>
            Table
            <select value={sourceTableId} onChange={(e) => setSourceTableId(e.target.value)}>
              <option value="">Choose a table</option>
              {project.reward_tables.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          </label>
          <button type="button" onClick={addSource}>
            Add source
          </button>
        </div>
      </div>
    );
  }

  function renderTables() {
    if (project === null) return null;
    return (
      <div>
        {renderFormIssues()}
        <div className="editor-form">
          <label>
            New table name
            <input value={tableName} onChange={(e) => setTableName(e.target.value)} />
          </label>
          <button type="button" onClick={addTable}>
            Add table
          </button>
        </div>
        {project.reward_tables.length === 0 ? (
          <p className="muted">No tables yet. Add one above to start editing outcomes.</p>
        ) : (
          <div className="table-list">
            {project.reward_tables.map((t) => (
              <button
                key={t.id}
                type="button"
                className={t.id === activeTable?.id ? "nav-item active" : "nav-item"}
                onClick={() => setActiveTableId(t.id)}
              >
                {t.name}
              </button>
            ))}
          </div>
        )}
        {activeTable !== null && (
          <div className="table-editor">
            <div className="field">
              <label htmlFor="table-name">Table name</label>
              <input
                id="table-name"
                value={activeTable.name}
                onChange={(e) => updateActiveTable({ name: e.target.value })}
              />
            </div>
            <button type="button" onClick={deleteActiveTable}>
              Delete table
            </button>
            <div className="field">
              <label htmlFor="mechanic">Mechanic</label>
              <select
                id="mechanic"
                value={activeTable.selection.mechanic}
                onChange={(e) => {
                  const mechanic = e.target.value;
                  if (mechanic === "weighted_single") setSelection({ mechanic });
                  else if (mechanic === "independent_rolls") setSelection({ mechanic });
                  else
                    setSelection({
                      mechanic: "multiple_weighted",
                      draws: { min: 1, max: 1 },
                      replacement: true,
                    });
                }}
              >
                <option value="weighted_single">Weighted single</option>
                <option value="independent_rolls">Independent rolls</option>
                <option value="multiple_weighted">Multiple weighted</option>
              </select>
            </div>
            {activeTable.selection.mechanic === "multiple_weighted" && (
              <div className="editor-form">
                <label>
                  Draws min
                  <input
                    type="number"
                    min={1}
                    value={activeTable.selection.draws.min}
                    onChange={(e) => {
                      const current = activeTable.selection as Extract<
                        SelectionConfig,
                        { mechanic: "multiple_weighted" }
                      >;
                      setSelection({
                        mechanic: "multiple_weighted",
                        draws: { ...current.draws, min: numberValue(e.target.value, "draws min") },
                        replacement: current.replacement,
                      });
                    }}
                  />
                </label>
                <label>
                  Draws max
                  <input
                    type="number"
                    min={1}
                    value={activeTable.selection.draws.max}
                    onChange={(e) => {
                      const current = activeTable.selection as Extract<
                        SelectionConfig,
                        { mechanic: "multiple_weighted" }
                      >;
                      setSelection({
                        mechanic: "multiple_weighted",
                        draws: { ...current.draws, max: numberValue(e.target.value, "draws max") },
                        replacement: current.replacement,
                      });
                    }}
                  />
                </label>
                <label className="checkbox-label">
                  <input
                    type="checkbox"
                    checked={activeTable.selection.replacement}
                    onChange={(e) => {
                      const current = activeTable.selection as Extract<
                        SelectionConfig,
                        { mechanic: "multiple_weighted" }
                      >;
                      setSelection({
                        mechanic: "multiple_weighted",
                        draws: current.draws,
                        replacement: e.target.checked,
                      });
                    }}
                  />
                  With replacement
                </label>
              </div>
            )}
            <h3>Outcomes</h3>
            {activeTable.outcomes.length === 0 ? (
              <p className="muted">No outcomes yet.</p>
            ) : (
              activeTable.outcomes.map((outcome) => (
                <div className="outcome-row" key={outcome.id}>
                  <label>
                    Item
                    <select
                      value={outcome.item_id}
                      onChange={(e) => updateOutcome(outcome.id, { item_id: e.target.value })}
                    >
                      {project.items.map((i) => (
                        <option key={i.id} value={i.id}>
                          {i.name}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Weight
                    <input
                      type="number"
                      step="any"
                      value={outcome.weight}
                      onChange={(e) =>
                        updateOutcome(outcome.id, { weight: numberValue(e.target.value, "weight") })
                      }
                    />
                  </label>
                  {activeTable.selection.mechanic === "independent_rolls" && (
                    <label>
                      Probability
                      <input
                        type="number"
                        step="any"
                        min={0}
                        max={1}
                        value={outcome.probability ?? ""}
                        onChange={(e) =>
                          updateOutcome(outcome.id, {
                            probability: numberValue(e.target.value, "probability"),
                          })
                        }
                      />
                    </label>
                  )}
                  <label>
                    Qty min
                    <input
                      type="number"
                      min={1}
                      step={1}
                      value={outcome.quantity.min}
                      onChange={(e) =>
                        updateOutcome(outcome.id, {
                          quantity: {
                            ...outcome.quantity,
                            min: numberValue(e.target.value, "quantity min"),
                          },
                        })
                      }
                    />
                  </label>
                  <label>
                    Qty max
                    <input
                      type="number"
                      min={1}
                      step={1}
                      value={outcome.quantity.max}
                      onChange={(e) =>
                        updateOutcome(outcome.id, {
                          quantity: {
                            ...outcome.quantity,
                            max: numberValue(e.target.value, "quantity max"),
                          },
                        })
                      }
                    />
                  </label>
                  <label className="checkbox-label">
                    <input
                      type="checkbox"
                      checked={outcome.enabled}
                      onChange={(e) => updateOutcome(outcome.id, { enabled: e.target.checked })}
                    />
                    Enabled
                  </label>
                  <button
                    type="button"
                    onClick={() =>
                      updateActiveTable({
                        outcomes: activeTable.outcomes.filter((o) => o.id !== outcome.id),
                      })
                    }
                  >
                    Remove
                  </button>
                </div>
              ))
            )}
            <button type="button" onClick={addOutcome}>
              Add outcome
            </button>
          </div>
        )}
      </div>
    );
  }

  const showEmptyState = project === null;
  const showEditor =
    project !== null &&
    (activeId === "projects" || activeId === "tables" || activeId === "simulate");

  return (
    <div className="app">
      <header className="topbar">
        <span className="brand">LootLoop</span>
        <label className="project-select">
          <span>Project</span>
          <select aria-label="Select project" disabled={project === null}>
            {project === null ? (
              <option>No project loaded</option>
            ) : (
              <option value={project.id}>{project.name}</option>
            )}
          </select>
        </label>
        <span className="spacer" />
        <span className="version">in development</span>
      </header>
      <div className="body">
        <nav className="sidenav" aria-label="Sections">
          {SECTIONS.map((section) => (
            <button
              key={section.id}
              type="button"
              className={section.id === activeId ? "nav-item active" : "nav-item"}
              aria-current={section.id === activeId ? "page" : undefined}
              onClick={() => setActiveId(section.id)}
            >
              {section.label}
            </button>
          ))}
        </nav>
        <main className="main">
          {notice !== null && (
            <div
              className={notice.kind === "error" ? "notice error" : "notice"}
              role={notice.kind === "error" ? "alert" : "status"}
            >
              <span>{notice.text}</span>
              <button type="button" onClick={() => setNotice(null)}>
                Dismiss
              </button>
            </div>
          )}
          <h1>{active.heading}</h1>
          {showEditor && activeId === "projects" && renderProjects()}
          {showEditor && activeId === "tables" && renderTables()}
          {showEditor && activeId === "simulate" && renderSimulate()}
          {showEmptyState && (
            <section className="panel empty-state">
              <h2>{active.emptyTitle}</h2>
              <p>{active.emptyText}</p>
              <button type="button" onClick={sectionAction}>
                {active.id === "projects" ? "New project" : "Open a project"}
              </button>
            </section>
          )}
          {!showEmptyState && !showEditor && (
            <section className="panel empty-state">
              <h2>{active.emptyTitle}</h2>
              <p>{active.emptyText}</p>
              <button type="button" onClick={sectionAction}>
                Continue
              </button>
            </section>
          )}
        </main>
      </div>
    </div>
  );
}

export default App;
