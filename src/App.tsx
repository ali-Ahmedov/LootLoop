import { useState } from "react";
import "./App.css";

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

function App() {
  const [activeId, setActiveId] = useState<SectionId>("projects");
  const [notice, setNotice] = useState<{ kind: "info" | "error"; text: string } | null>(null);
  const active = SECTIONS.find((section) => section.id === activeId)!;

  return (
    <div className="app">
      <header className="topbar">
        <span className="brand">LootLoop</span>
        <label className="project-select">
          <span>Project</span>
          <select aria-label="Select project" disabled>
            <option>No project loaded</option>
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
          <section className="panel empty-state">
            <h2>{active.emptyTitle}</h2>
            <p>{active.emptyText}</p>
            <button
              type="button"
              onClick={() =>
                setNotice(
                  active.id === "projects"
                    ? { kind: "info", text: "Project creation is not available yet." }
                    : { kind: "error", text: "No project is loaded yet." },
                )
              }
            >
              {active.id === "projects" ? "New project" : "Open a project"}
            </button>
          </section>
        </main>
      </div>
    </div>
  );
}

export default App;
