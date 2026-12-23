import { useState } from "react";
import "./App.css";
import { emptyProject, nextId, type Outcome, type Project, type SelectionConfig } from "./model";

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
  const active = SECTIONS.find((section) => section.id === activeId)!;
  const activeTable = project?.reward_tables.find((t) => t.id === activeTableId) ?? null;

  const showError = (text: string) => setNotice({ kind: "error", text });
  const showInfo = (text: string) => setNotice({ kind: "info", text });

  function createProject() {
    setProject(emptyProject());
    setActiveTableId(null);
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
    const name = categoryName.trim();
    if (name === "") {
      showError("Category name must not be empty.");
      return;
    }
    const id = nextId(
      "cat",
      project.categories.map((c) => c.id),
    );
    setProject({ ...project, categories: [...project.categories, { id, name }] });
    setCategoryName("");
  }

  function addItem() {
    if (project === null) return;
    const name = itemName.trim();
    if (name === "") {
      showError("Item name must not be empty.");
      return;
    }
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

  function addTable() {
    if (project === null) return;
    const name = tableName.trim();
    if (name === "") {
      showError("Table name must not be empty.");
      return;
    }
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
    if (project === null || activeTable === null) return;
    const outcomes = activeTable.outcomes.map((o) => {
      const next = { ...o };
      if (selection.mechanic === "independent_rolls") {
        if (next.probability === undefined) next.probability = 0.5;
      } else {
        delete next.probability;
      }
      return next;
    });
    updateActiveTable({ selection, outcomes });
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
    if (activeTable.selection.mechanic === "independent_rolls") {
      outcome.probability = 0.5;
    }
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
    try {
      const parsed: unknown = JSON.parse(await file.text());
      if (parsed === null || typeof parsed !== "object") {
        throw new Error("not a project object");
      }
      const candidate = parsed as Project;
      if (
        typeof candidate.id !== "string" ||
        typeof candidate.name !== "string" ||
        !Array.isArray(candidate.items) ||
        !Array.isArray(candidate.reward_tables)
      ) {
        throw new Error("missing project fields");
      }
      const normalized: Project = {
        id: candidate.id,
        name: candidate.name,
        items: Array.isArray(candidate.items) ? candidate.items : [],
        categories: Array.isArray(candidate.categories) ? candidate.categories : [],
        variables: Array.isArray(candidate.variables) ? candidate.variables : [],
        reward_sources: Array.isArray(candidate.reward_sources) ? candidate.reward_sources : [],
        reward_tables: candidate.reward_tables,
      };
      setProject(normalized);
      setActiveTableId(normalized.reward_tables[0]?.id ?? null);
      showInfo("Project imported.");
    } catch {
      showError("Could not import that file as a LootLoop project.");
    }
  }

  function numberValue(raw: string): number {
    const value = Number(raw);
    return Number.isFinite(value) ? value : 0;
  }

  function renderProjects() {
    if (project === null) return null;
    return (
      <div>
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
              hidden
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
          <ul className="list">
            {project.categories.map((c) => (
              <li key={c.id}>
                {c.name} <span className="muted">({c.id})</span>
              </li>
            ))}
          </ul>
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
          <ul className="list">
            {project.items.map((i) => (
              <li key={i.id}>
                {i.name} <span className="muted">({i.id})</span>
              </li>
            ))}
          </ul>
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
      </div>
    );
  }

  function renderTables() {
    if (project === null) return null;
    return (
      <div>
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
          <p className="muted">No tables yet.</p>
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
                        draws: { ...current.draws, min: numberValue(e.target.value) },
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
                        draws: { ...current.draws, max: numberValue(e.target.value) },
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
                        updateOutcome(outcome.id, { weight: numberValue(e.target.value) })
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
                        value={outcome.probability ?? 0}
                        onChange={(e) =>
                          updateOutcome(outcome.id, { probability: numberValue(e.target.value) })
                        }
                      />
                    </label>
                  )}
                  <label>
                    Qty min
                    <input
                      type="number"
                      min={1}
                      value={outcome.quantity.min}
                      onChange={(e) =>
                        updateOutcome(outcome.id, {
                          quantity: { ...outcome.quantity, min: numberValue(e.target.value) },
                        })
                      }
                    />
                  </label>
                  <label>
                    Qty max
                    <input
                      type="number"
                      min={1}
                      value={outcome.quantity.max}
                      onChange={(e) =>
                        updateOutcome(outcome.id, {
                          quantity: { ...outcome.quantity, max: numberValue(e.target.value) },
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

  const showEmptyState =
    project === null || (activeId === "tables" && project.reward_tables.length === 0);
  const showEditor =
    project !== null &&
    (activeId === "projects" || (activeId === "tables" && project.reward_tables.length > 0));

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
