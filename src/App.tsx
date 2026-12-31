import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import "./App.css";
import {
  PRESET_FILES,
  emptyProject,
  nextId,
  type Assertion,
  type AssertionResult,
  type CompareResponse,
  type ExactSummary,
  type Outcome,
  type Project,
  type SelectionConfig,
  type SavedProjectSummary,
  type SimulationResult,
} from "./model";
import {
  buildReport,
  errorText,
  parseAssertionResultsEnvelope,
  parseCompareEnvelope,
  importRejection,
  parseExactEnvelope,
  parseProjectJson,
  parseSimulationEnvelope,
  projectFormIssues,
  validateRunInputs,
} from "./project";
import {
  V2_PRESET_DESCRIPTIONS,
  V2_PRESET_FILES,
  agentApply,
  agentExecute,
  agentPropose,
  cancelV2Run,
  histogramBins,
  inspectV2Project,
  runV2Scenario,
  validateV2Project,
  type V2RunReport,
} from "./v2";

type SectionId = "projects" | "tables" | "simulate" | "assertions" | "compare" | "v2";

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
  {
    id: "v2",
    label: "V2 scenarios",
    heading: "V2 scenarios",
    emptyTitle: "Paste a v2 project",
    emptyText: "Paste a schema v2 project JSON, validate it, then run a scenario with a seed.",
  },
];

interface Notice {
  kind: "info" | "error";
  text: string;
}

function isSavedSummary(e: unknown): e is SavedProjectSummary {
  return (
    e !== null &&
    typeof e === "object" &&
    typeof (e as { id: unknown }).id === "string" &&
    typeof (e as { name: unknown }).name === "string" &&
    typeof (e as { updated_at: unknown }).updated_at === "number"
  );
}

function downloadJson(filename: string, value: unknown) {
  const blob = new Blob([JSON.stringify(value, null, 2) + "\n"], {
    type: "application/json",
  });
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

function App() {
  const [activeId, setActiveId] = useState<SectionId>("projects");
  const [notice, setNotice] = useState<Notice | null>(null);
  const [v2Json, setV2Json] = useState("");
  const [agentLog, setAgentLog] = useState<string[]>([]);
  const [agentProposal, setAgentProposal] = useState<Record<string, unknown> | null>(null);
  const [agentVersion, setAgentVersion] = useState<string | null>(null);
  const [v2Seed, setV2Seed] = useState("42");
  const [v2Result, setV2Result] = useState("");
  const [v2Busy, setV2Busy] = useState(false);
  const [v2PresetFile, setV2PresetFile] = useState(V2_PRESET_FILES[0]);
  const [v2Report, setV2Report] = useState<V2RunReport | null>(null);
  const [v2Runs, setV2Runs] = useState("1");
  const [v2ScenarioId, setV2ScenarioId] = useState<string | null>(null);
  const [project, setProject] = useState<Project | null>(null);
  const [activeTableId, setActiveTableId] = useState<string | null>(null);
  const [categoryName, setCategoryName] = useState("");
  const [itemName, setItemName] = useState("");
  const [itemCategoryId, setItemCategoryId] = useState("");
  const [tableName, setTableName] = useState("");
  const [presetFile, setPresetFile] = useState(PRESET_FILES[0]);
  const [variableName, setVariableName] = useState("");
  const [variableKind, setVariableKind] = useState<"numeric" | "tag">("numeric");
  const [variableValue, setVariableValue] = useState("");
  const [sourceName, setSourceName] = useState("");
  const [sourceTableId, setSourceTableId] = useState("");
  const [simSourceId, setSimSourceId] = useState("");
  const [assertions, setAssertions] = useState<Assertion[]>([]);
  const [assertKind, setAssertKind] = useState<Assertion["kind"]>("probability_range");
  const [assertTargetKind, setAssertTargetKind] = useState<"outcome" | "item">("outcome");
  const [assertTargetId, setAssertTargetId] = useState("");
  const [assertMin, setAssertMin] = useState("0.2");
  const [assertMax, setAssertMax] = useState("0.3");
  const [assertAttempts, setAssertAttempts] = useState("20");
  const [assertResults, setAssertResults] = useState<AssertionResult[] | null>(null);
  const [baselineSnapshot, setBaselineSnapshot] = useState<Project | null>(null);
  const [baselineSourceId, setBaselineSourceId] = useState("");
  const [compareResult, setCompareResult] = useState<CompareResponse | null>(null);
  const [panelBusy, setPanelBusy] = useState(false);
  const [savedProjects, setSavedProjects] = useState<SavedProjectSummary[]>([]);
  const [selectedSavedId, setSelectedSavedId] = useState("");
  const [savedSnapshot, setSavedSnapshot] = useState<string | null>(null);
  const [seedText, setSeedText] = useState("42");
  const [iterationsText, setIterationsText] = useState("1000");
  const [running, setRunning] = useState(false);
  const [simResult, setSimResult] = useState<SimulationResult | null>(null);
  const [exactResult, setExactResult] = useState<ExactSummary | null>(null);
  const [runLabel, setRunLabel] = useState<string | null>(null);
  const [runSourceId, setRunSourceId] = useState<string | null>(null);
  const [runTable, setRunTable] = useState<Project["reward_tables"][number] | null>(null);
  const [assertSourceId, setAssertSourceId] = useState<string | null>(null);
  const projectRef = useRef<Project | null>(null);
  const baselineRef = useRef<Project | null>(null);
  const assertionsRef = useRef<Assertion[]>([]);

  useEffect(() => {
    projectRef.current = project;
  }, [project]);

  useEffect(() => {
    baselineRef.current = baselineSnapshot;
  }, [baselineSnapshot]);

  useEffect(() => {
    assertionsRef.current = assertions;
  }, [assertions]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const raw = await invoke<unknown>("list_projects_command");
        if (cancelled || !Array.isArray(raw)) return;
        const summaries = raw.filter(isSavedSummary);
        let firstError: string | null = null;
        let loadedOk = false;
        for (const summary of summaries) {
          if (cancelled) return;
          try {
            const loaded = await invoke<Project | null>("load_project_command", {
              id: summary.id,
            });
            if (loaded === null) {
              firstError = `saved project ${summary.id} no longer exists`;
              continue;
            }
            const parsed = parseProjectJson(JSON.stringify(loaded));
            if (!parsed.ok) {
              firstError = parsed.error;
              continue;
            }
            if (cancelled) return;
            setProject(parsed.project);
            setSavedSnapshot(JSON.stringify(parsed.project));
            setActiveTableId(parsed.project.reward_tables[0]?.id ?? null);
            setSelectedSavedId(summary.id);
            loadedOk = true;
            break;
          } catch (error) {
            firstError = errorText(error);
          }
        }
        if (!cancelled && !loadedOk && summaries.length > 0) {
          showError(`Saved projects could not be loaded: ${firstError ?? "none were readable"}`);
        }
      } catch {
        return;
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    setSimResult(null);
    setExactResult(null);
    setRunLabel(null);
    setRunSourceId(null);
    setRunTable(null);
    setAssertResults(null);
    setCompareResult(null);
  }, [project]);
  const active = SECTIONS.find((section) => section.id === activeId)!;
  const activeTable = project?.reward_tables.find((t) => t.id === activeTableId) ?? null;
  const simSource =
    project?.reward_sources.find((s) => s.id === simSourceId) ?? project?.reward_sources[0];
  const formIssues = project === null ? [] : projectFormIssues(project);
  const dirtyUnsaved = project !== null && JSON.stringify(project) !== savedSnapshot;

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
      setRunSourceId(source.id);
      setRunTable(snapshot.reward_tables.find((t) => t.id === source.table_id) ?? null);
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
    setSavedSnapshot(null);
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
    const issues = projectFormIssues(project);
    if (issues.length > 0) {
      showError(
        `Export blocked: ${issues.length} issue(s) must be fixed first. First: ${issues[0]}`,
      );
      return;
    }
    downloadJson(`${project.id}.json`, { schema_version: 1, project });
    showInfo("Project JSON exported.");
  }

  function applyImportedProject(next: Project) {
    setProject(next);
    setSavedSnapshot(null);
    setActiveTableId(next.reward_tables[0]?.id ?? null);
    resetDrafts();
  }

  function beginImport(next: Project, needsConfirm: boolean, confirmText: string): boolean {
    const rejection = importRejection(next);
    if (rejection !== null) {
      showError(`Rejected: ${rejection}`);
      return false;
    }
    if (needsConfirm && !window.confirm(confirmText)) return false;
    return true;
  }

  async function loadPreset() {
    try {
      const response = await fetch(`presets/${presetFile}`);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const result = parseProjectJson(await response.text());
      if (!result.ok) {
        showError(`Preset is invalid: ${result.error}`);
        return;
      }
      if (
        !beginImport(
          result.project,
          project !== null,
          "Loading a preset will replace the current project. Continue?",
        )
      ) {
        return;
      }
      applyImportedProject(result.project);
      showInfo("Preset loaded.");
    } catch (error) {
      showError(errorText(error));
    }
  }

  function renderPresetLoader() {
    return (
      <div className="editor-form">
        <label>
          Preset
          <select value={presetFile} onChange={(e) => setPresetFile(e.target.value)}>
            {PRESET_FILES.map((preset) => (
              <option key={preset} value={preset}>
                {preset.replace(".json", "").split("-").join(" ")}
              </option>
            ))}
          </select>
        </label>
        <button type="button" onClick={() => void loadPreset()}>
          Load preset
        </button>
      </div>
    );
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
    const result = parseProjectJson(await file.text());
    if (!result.ok) {
      showError(`Could not import that file: ${result.error}`);
      return;
    }
    if (
      !beginImport(result.project, hasWork, "Importing will replace the current project. Continue?")
    ) {
      return;
    }
    applyImportedProject(result.project);
    showInfo("Project imported.");
  }

  async function refreshSavedProjects(): Promise<SavedProjectSummary[]> {
    const raw = await invoke<unknown>("list_projects_command");
    if (!Array.isArray(raw)) throw new Error("saved project list must be an array");
    const summaries = raw.filter(isSavedSummary);
    setSavedProjects(summaries);
    return summaries;
  }

  async function saveCurrentProject() {
    if (project === null) return;
    try {
      await invoke("save_project_command", { project });
      await refreshSavedProjects();
      setSelectedSavedId(project.id);
      setSavedSnapshot(JSON.stringify(project));
      showInfo("Project saved.");
    } catch (error) {
      showError(errorText(error));
    }
  }

  async function loadSavedProject() {
    if (selectedSavedId === "") return;
    if (dirtyUnsaved && !window.confirm("Discard unsaved changes and load the saved project?")) {
      return;
    }
    try {
      const loaded = await invoke<Project | null>("load_project_command", {
        id: selectedSavedId,
      });
      if (loaded === null) {
        showError("Saved project no longer exists.");
        await refreshSavedProjects();
        return;
      }
      const parsed = parseProjectJson(JSON.stringify(loaded));
      if (!parsed.ok) {
        showError(`Saved project is invalid: ${parsed.error}`);
        return;
      }
      setProject(parsed.project);
      setSavedSnapshot(JSON.stringify(parsed.project));
      setActiveTableId(parsed.project.reward_tables[0]?.id ?? null);
      resetDrafts();
      showInfo("Project loaded.");
    } catch (error) {
      showError(errorText(error));
    }
  }

  async function deleteSavedProject() {
    if (selectedSavedId === "") return;
    if (!window.confirm("Delete the selected saved project? This cannot be undone.")) {
      return;
    }
    const wasCurrent = project?.id === selectedSavedId;
    try {
      const deleted = await invoke<boolean>("delete_project_command", { id: selectedSavedId });
      const summaries = await refreshSavedProjects();
      setSelectedSavedId(summaries[0]?.id ?? "");
      if (!deleted) {
        showError("Saved project no longer exists.");
        return;
      }
      if (wasCurrent) {
        setProject(null);
        setActiveTableId(null);
        setSavedSnapshot(null);
        showInfo("Saved project deleted and unloaded.");
      } else {
        showInfo("Saved project deleted.");
      }
    } catch (error) {
      showError(errorText(error));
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

  function describeAssertion(assertion: Assertion): string {
    const target = `${assertion.target.kind}:${assertion.target.id}`;
    if (assertion.kind === "max_probability") return `P(${target}) <= ${assertion.max}`;
    if (assertion.kind === "probability_within_attempts") {
      return `P(${target} in ${assertion.attempts} attempts) in ${assertion.min}..=${assertion.max}`;
    }
    const label = assertion.kind === "probability_range" ? `P(${target})` : `E[${target}]`;
    return `${label} in ${assertion.min}..=${assertion.max}`;
  }

  function targetOptionsFor(kind: "outcome" | "item"): string[] {
    if (project === null || simSource === undefined) return [];
    const table = project.reward_tables.find((t) => t.id === simSource.table_id);
    if (kind === "outcome") return table?.outcomes.map((o) => o.id) ?? [];
    return [...new Set(table?.outcomes.map((o) => o.item_id) ?? [])];
  }

  function addAssertion() {
    if (project === null || simSource === undefined) {
      showError("Add a reward source first.");
      return;
    }
    const options = targetOptionsFor(assertTargetKind);
    const targetId = options.includes(assertTargetId) ? assertTargetId : options[0];
    if (!targetId) {
      showError("Choose a target first.");
      return;
    }
    const target =
      assertTargetKind === "outcome"
        ? { kind: "outcome" as const, id: targetId }
        : { kind: "item" as const, id: targetId };
    const parseBound = (raw: string, label: string): number | null => {
      const value = Number(raw);
      if (raw.trim() === "" || !Number.isFinite(value)) {
        showError(`Invalid ${label} value.`);
        return null;
      }
      return value;
    };
    const max = parseBound(assertMax, "maximum");
    if (max === null) return;
    let assertion: Assertion;
    if (assertKind === "max_probability") {
      assertion = { kind: assertKind, target, max };
    } else {
      const min = parseBound(assertMin, "minimum");
      if (min === null) return;
      if (assertKind === "probability_within_attempts") {
        const attempts = Number(assertAttempts);
        if (!Number.isSafeInteger(attempts) || attempts < 1) {
          showError("Attempts must be a positive integer.");
          return;
        }
        assertion = { kind: assertKind, target, attempts, min, max };
      } else {
        assertion = { kind: assertKind, target, min, max };
      }
    }
    setAssertions([...assertions, assertion]);
    setAssertResults(null);
    setCompareResult(null);
  }

  async function evaluateAssertions() {
    if (project === null || simSource === undefined) return;
    const snapshotProject = project;
    const snapshotAssertions = assertions;
    setPanelBusy(true);
    try {
      const raw = await invoke<unknown>("evaluate_assertions_command", {
        project: snapshotProject,
        sourceId: simSource.id,
        assertions: snapshotAssertions,
      });
      if (projectRef.current !== snapshotProject || assertionsRef.current !== snapshotAssertions) {
        showError("Project or assertions changed during evaluation — results discarded.");
        return;
      }
      const parsed = parseAssertionResultsEnvelope(raw);
      if (!parsed.ok) {
        showError(`Invalid assertion response: ${parsed.error}`);
        return;
      }
      setAssertResults(parsed.data);
      setAssertSourceId(simSource.id);
      showInfo("Assertions evaluated (exact).");
    } catch (error) {
      showError(errorText(error));
    } finally {
      setPanelBusy(false);
    }
  }

  async function runCompare() {
    if (project === null || baselineSnapshot === null || simSource === undefined) return;
    const baselineSource =
      baselineSnapshot.reward_sources.find((s) => s.id === baselineSourceId) ??
      baselineSnapshot.reward_sources[0];
    if (!baselineSource) {
      showError("Capture a baseline with a reward source first.");
      return;
    }
    const snapshotProject = project;
    const snapshotBaseline = baselineSnapshot;
    const snapshotAssertions = assertions;
    setPanelBusy(true);
    try {
      const raw = await invoke<unknown>("compare_command", {
        baselineProject: snapshotBaseline,
        candidateProject: snapshotProject,
        request: {
          baseline_source_id: baselineSource.id,
          candidate_source_id: simSource.id,
          assertions: snapshotAssertions,
        },
      });
      if (
        projectRef.current !== snapshotProject ||
        baselineRef.current !== snapshotBaseline ||
        assertionsRef.current !== snapshotAssertions
      ) {
        showError("Inputs changed during comparison — results discarded.");
        return;
      }
      const parsed = parseCompareEnvelope(raw);
      if (!parsed.ok) {
        showError(`Invalid comparison response: ${parsed.error}`);
        return;
      }
      setCompareResult(parsed.data);
      showInfo("Comparison complete.");
    } catch (error) {
      showError(errorText(error));
    } finally {
      setPanelBusy(false);
    }
  }

  function renderAssertions() {
    if (project === null) return null;
    const targetOptions = targetOptionsFor(assertTargetKind);
    const effectiveTargetId = targetOptions.includes(assertTargetId)
      ? assertTargetId
      : (targetOptions[0] ?? "");
    return (
      <div>
        {renderFormIssues()}
        {project.reward_sources.length === 0 ? (
          <p className="muted">Add a reward source in Projects first.</p>
        ) : (
          <>
            <div className="editor-form">
              <label>
                Reward source
                <select
                  disabled={panelBusy}
                  value={simSource?.id ?? ""}
                  onChange={(e) => {
                    setSimSourceId(e.target.value);
                    setAssertTargetId("");
                    setAssertResults(null);
                    setCompareResult(null);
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
                Assertion kind
                <select
                  disabled={panelBusy}
                  value={assertKind}
                  onChange={(e) => setAssertKind(e.target.value as Assertion["kind"])}
                >
                  <option value="probability_range">Probability range</option>
                  <option value="expected_quantity_range">Expected quantity range</option>
                  <option value="probability_within_attempts">Probability within attempts</option>
                  <option value="max_probability">Max probability</option>
                </select>
              </label>
              <label>
                Target kind
                <select
                  disabled={panelBusy}
                  value={assertTargetKind}
                  onChange={(e) => {
                    setAssertTargetKind(e.target.value as "outcome" | "item");
                    setAssertTargetId("");
                  }}
                >
                  <option value="outcome">Outcome</option>
                  <option value="item">Item</option>
                </select>
              </label>
              <label>
                Target
                <select
                  disabled={panelBusy}
                  value={effectiveTargetId}
                  onChange={(e) => setAssertTargetId(e.target.value)}
                >
                  {targetOptions.map((id) => (
                    <option key={id} value={id}>
                      {id}
                    </option>
                  ))}
                </select>
              </label>
              {assertKind !== "max_probability" && (
                <label>
                  Min
                  <input
                    disabled={panelBusy}
                    value={assertMin}
                    onChange={(e) => setAssertMin(e.target.value)}
                  />
                </label>
              )}
              <label>
                Max
                <input
                  disabled={panelBusy}
                  value={assertMax}
                  onChange={(e) => setAssertMax(e.target.value)}
                />
              </label>
              {assertKind === "probability_within_attempts" && (
                <label>
                  Attempts
                  <input
                    disabled={panelBusy}
                    value={assertAttempts}
                    onChange={(e) => setAssertAttempts(e.target.value)}
                  />
                </label>
              )}
              <button type="button" disabled={panelBusy} onClick={addAssertion}>
                Add assertion
              </button>
            </div>
            {assertions.length === 0 ? (
              <p className="muted">No assertions defined yet.</p>
            ) : (
              <ul className="list">
                {assertions.map((assertion, i) => (
                  <li key={`${describeAssertion(assertion)}-${i}`}>
                    {describeAssertion(assertion)}{" "}
                    <button
                      type="button"
                      disabled={panelBusy}
                      onClick={() => {
                        setAssertions(assertions.filter((_, j) => j !== i));
                        setAssertResults(null);
                        setCompareResult(null);
                      }}
                    >
                      Remove
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <button
              type="button"
              disabled={panelBusy || assertions.length === 0}
              onClick={() => void evaluateAssertions()}
            >
              {panelBusy ? "Evaluating…" : "Evaluate assertions"}
            </button>
            {assertResults !== null && (
              <ul className="list">
                {assertResults.map((result, i) => (
                  <li key={i} className={`status-${result.status}`}>
                    {assertions[i] ? `${describeAssertion(assertions[i])} — ` : ""}
                    {result.status.toUpperCase()}: {result.message}
                    {result.actual === null ? " (no exact value)" : ` (actual ${result.actual})`}
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    );
  }

  function captureBaseline() {
    if (project === null) return;
    setBaselineSnapshot(JSON.parse(JSON.stringify(project)) as Project);
    setBaselineSourceId("");
    setCompareResult(null);
  }

  function renderV2() {
    const agentLine = (text: string) => setAgentLog((previous) => [...previous.slice(-49), text]);
    const guidedWorkflow = async () => {
      try {
        const validated = await agentExecute(v2Json, { op: "validate" });
        agentLine(`validate: ok=${String(validated.ok)}`);
        const seed = Number(v2Seed) || 42;
        const ran = await agentExecute(v2Json, { op: "run", seed });
        agentLine(
          `run: attempts=${String(ran.attempts_done)} stopped_by=${String(ran.stopped_by)}`,
        );
        const parsed = JSON.parse(v2Json) as {
          project?: {
            variables?: Array<{ id: string; role: string; default?: number }>;
            scenarios?: Array<{ id: string }>;
          };
        };
        const derived = parsed.project?.variables?.find((v) => v.role === "derived");
        if (derived) {
          const explained = await agentExecute(v2Json, {
            op: "explain",
            variable: derived.id,
          });
          agentLine(
            `explain ${derived.id}: value=${JSON.stringify(explained.value)} via ${String((explained.resolutions as unknown[] | undefined)?.length ?? 0)} resolutions`,
          );
        }
        const input = parsed.project?.variables?.find(
          (v) => v.role === "input" && typeof v.default === "number",
        );
        const scenarioId = parsed.project?.scenarios?.[0]?.id;
        if (input && scenarioId) {
          const change = {
            kind: "set_scenario_input",
            scenario: scenarioId,
            variable: input.id,
            value: Number(input.default) * 1.15,
          };
          const proposed = await agentPropose(
            v2Json,
            change,
            "guided workflow demo: +15% on first input",
            agentVersion,
          );
          setAgentProposal({ ...proposed, change });
          setAgentVersion(String(proposed.version));
          agentLine(
            `proposal ${String((proposed.record as Record<string, unknown>)?.id)} valid=${String((proposed.record as Record<string, unknown>)?.validation)}`,
          );
        }
      } catch (error) {
        agentLine(`error: ${String(error)}`);
      }
    };
    const approveProposal = async () => {
      if (!agentProposal) return;
      try {
        const result = await agentApply(
          v2Json,
          agentProposal.change as Record<string, unknown>,
          agentVersion,
        );
        setV2Json(String(result.project_json));
        setAgentVersion(String(result.version));
        setAgentProposal(null);
        agentLine(`applied: new version ${String(result.version)}`);
      } catch (error) {
        agentLine(`apply failed: ${String(error)}`);
      }
    };
    const loadV2Preset = async () => {
      try {
        const response = await fetch(`presets-v2/${v2PresetFile}`);
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const text = await response.text();
        setV2Json(text);
        setV2Report(null);
        setV2ScenarioId(null);
        await validateV2Project(text);
        setNotice({ kind: "info", text: "Preset loaded and valid." });
      } catch (error) {
        setNotice({ kind: "error", text: String(error) });
      }
    };
    const runValidate = async () => {
      setV2Busy(true);
      try {
        const data = await validateV2Project(v2Json);
        setV2Result(JSON.stringify(data, null, 2));
        setNotice({ kind: "info", text: "V2 project is valid" });
      } catch (error) {
        setNotice({ kind: "error", text: String(error) });
      } finally {
        setV2Busy(false);
      }
    };
    const runScenario = async () => {
      setV2Busy(true);
      try {
        const seedText = v2Seed.trim();
        if (!/^\d+$/.test(seedText) || Number(seedText) > 4294967295) {
          setNotice({
            kind: "error",
            text: "Seed must be an integer between 0 and 4294967295",
          });
          setV2Busy(false);
          return;
        }
        const seed = Number(seedText);
        const parsedRuns = Number(v2Runs);
        if (
          !Number.isFinite(parsedRuns) ||
          Math.trunc(parsedRuns) < 1 ||
          Math.trunc(parsedRuns) > 100000
        ) {
          setNotice({
            kind: "error",
            text: "Runs must be an integer between 1 and 100000",
          });
          setV2Busy(false);
          return;
        }
        const runs = Math.trunc(parsedRuns);
        const report = await runV2Scenario(v2Json, v2ScenarioId, seed, runs);
        setV2Report(report);
        setV2Result(JSON.stringify(report, null, 2));
        setNotice({ kind: "info", text: "V2 scenario completed" });
      } catch (error) {
        setNotice({ kind: "error", text: String(error) });
      } finally {
        setV2Busy(false);
      }
    };
    const v2ScenarioIds: string[] = (() => {
      try {
        const parsed = JSON.parse(v2Json) as {
          project?: { scenarios?: { id?: unknown }[] };
        };
        const list = parsed.project?.scenarios ?? [];
        return list
          .map((scenario) => scenario.id)
          .filter((id): id is string => typeof id === "string");
      } catch {
        return [];
      }
    })();
    return (
      <section className="panel">
        <p>
          Paste a schema v2 project JSON (see the bundled fixtures and the CLI schema), validate it,
          then run its first scenario with a seed. Results are exact where supported, otherwise
          simulated.
        </p>
        <div className="editor-form">
          <label>
            Preset
            <select value={v2PresetFile} onChange={(event) => setV2PresetFile(event.target.value)}>
              {V2_PRESET_FILES.map((preset) => (
                <option key={preset} value={preset}>
                  {preset.replace(".json", "").split("-").join(" ")}
                </option>
              ))}
            </select>
          </label>
          <button type="button" onClick={() => void loadV2Preset()}>
            Load preset
          </button>
        </div>
        <p>{V2_PRESET_DESCRIPTIONS[v2PresetFile]}</p>
        {(() => {
          const summary = inspectV2Project(v2Json);
          if (!summary) return null;
          return (
            <div className="v2-inspector">
              <strong>Model inspector</strong>
              <p>
                Entity definitions: {summary.entityDefs.length || "none"} · Instances:{" "}
                {summary.entityCount} · Subsystems: {summary.subsystems.length || "none"}
              </p>
              {summary.entityDefs.length > 0 && (
                <ul>
                  {summary.entityDefs.map((id) => (
                    <li key={id}>entity def: {id}</li>
                  ))}
                </ul>
              )}
              {summary.subsystems.length > 0 && (
                <ul>
                  {summary.subsystems.map((id) => (
                    <li key={id}>subsystem: {id}</li>
                  ))}
                </ul>
              )}
            </div>
          );
        })()}
        <div className="v2-inspector">
          <strong>Agent workflow</strong>
          <p>
            Guided demo over the agent operation layer: validate, run, explain a derived variable,
            then propose a parameter change for your approval. Nothing is applied without approval.
          </p>
          <button type="button" onClick={() => void guidedWorkflow()}>
            Run guided workflow
          </button>{" "}
          {agentProposal !== null && (
            <button type="button" onClick={() => void approveProposal()}>
              Approve &amp; apply proposal
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              setAgentProposal(null);
              agentLine("proposal dismissed (baseline unchanged)");
            }}
            disabled={agentProposal === null}
          >
            Reject proposal
          </button>
          {agentVersion !== null && <p>Model version: {agentVersion}</p>}
          {agentLog.length > 0 && (
            <ul>
              {agentLog.map((line, index) => (
                <li key={index}>{line}</li>
              ))}
            </ul>
          )}
        </div>
        <label>
          Project JSON
          <textarea
            value={v2Json}
            onChange={(event) => setV2Json(event.target.value)}
            rows={12}
            cols={72}
          />
        </label>
        <label>
          Seed
          <input value={v2Seed} onChange={(event) => setV2Seed(event.target.value)} />
        </label>
        <label>
          Runs
          <input value={v2Runs} onChange={(event) => setV2Runs(event.target.value)} />
        </label>
        {v2ScenarioIds.length > 0 && (
          <label>
            Scenario
            <select
              value={v2ScenarioId ?? ""}
              onChange={(event) => {
                setV2ScenarioId(event.target.value === "" ? null : event.target.value);
                setV2Report(null);
                setV2Result("");
              }}
            >
              <option value="">First scenario</option>
              {v2ScenarioIds.map((id) => (
                <option key={id} value={id}>
                  {id}
                </option>
              ))}
            </select>
          </label>
        )}
        <div>
          <button type="button" disabled={v2Busy} onClick={runValidate}>
            Validate
          </button>{" "}
          <button type="button" disabled={v2Busy} onClick={runScenario}>
            Run scenario
          </button>{" "}
          <button
            type="button"
            disabled={!v2Busy}
            onClick={() => void cancelV2Run().catch(() => undefined)}
          >
            Cancel run
          </button>
        </div>
        {v2Report !== null && "attempts_done" in v2Report && (
          <div className="v2-summary">
            <p>
              {v2Report.exact.exact_success_probability !== undefined
                ? `Exact success probability: ${v2Report.exact.exact_success_probability}`
                : "Exact probability unsupported — simulation result"}
            </p>
            {v2Report.exact.exact_expected_attempts !== undefined && (
              <p>Expected attempts to success: {v2Report.exact.exact_expected_attempts}</p>
            )}
            {v2Report.samples !== null && (
              <p>
                Tracked value over {v2Report.samples.count} attempts — mean: {v2Report.samples.mean}
                , median: {v2Report.samples.p50}, stddev: {v2Report.samples.stddev}
              </p>
            )}
            {v2Report.samples !== null &&
              v2Report.samples.series !== null &&
              v2Report.samples.series.length > 1 &&
              (() => {
                const series = v2Report.samples?.series ?? [];
                if (series.length <= 1) {
                  return null;
                }
                const min = Math.min(...series);
                const max = Math.max(...series);
                const range = max - min;
                const points = series
                  .map(
                    (value, index) =>
                      `${(index / (series.length - 1)) * 260},${55 - (range === 0 ? 0 : ((value - min) / range) * 50)}`,
                  )
                  .join(" ");
                return (
                  <svg width="260" height="60" role="img" aria-label="Tracked value over attempts">
                    <polyline fill="none" stroke="currentColor" points={points} />
                  </svg>
                );
              })()}
            {v2Report.samples !== null &&
              v2Report.samples.series !== null &&
              v2Report.samples.series.length > 1 &&
              (() => {
                const bins = histogramBins(v2Report.samples?.series ?? []);
                if (bins.length === 0) {
                  return null;
                }
                const maxCount = Math.max(...bins.map((bin) => bin.count));
                const barWidth = 260 / bins.length;
                return (
                  <svg width="260" height="60" role="img" aria-label="Tracked value distribution">
                    {bins.map((bin, i) => {
                      const height = maxCount === 0 ? 0 : (bin.count / maxCount) * 45;
                      return (
                        <rect
                          key={i}
                          x={i * barWidth}
                          y={50 - height}
                          width={Math.max(1, barWidth - 1)}
                          height={height}
                          fill="currentColor"
                        >
                          <title>
                            {bin.lo} to {bin.hi}: {bin.count}
                          </title>
                        </rect>
                      );
                    })}
                  </svg>
                );
              })()}
            <p>
              Attempts: {v2Report.attempts_done}
              {v2Report.stopped_by !== null && ` (stopped by ${v2Report.stopped_by})`}
            </p>
            {Object.entries(v2Report.grants_total).map(([item, quantity]) => (
              <p key={item}>
                {item}: {quantity} granted
              </p>
            ))}
            {Object.entries(v2Report.final_state).map(([name, value]) => (
              <p key={name}>
                {name}: {String(value)}
              </p>
            ))}
          </div>
        )}
        {v2Report !== null && "runs" in v2Report && (
          <div className="v2-summary">
            <p>
              {v2Report.exact.exact_success_probability !== undefined
                ? `Exact success probability: ${v2Report.exact.exact_success_probability}`
                : "Exact probability unsupported — simulation result"}
            </p>
            <p>
              Ran {v2Report.runs} times from seed {v2Report.seed}
            </p>
            {Object.entries(v2Report.mean_grants_total).map(([item, quantity]) => (
              <p key={item}>
                {item}: {quantity} granted on average per run
              </p>
            ))}
          </div>
        )}
        {v2Result !== "" && <pre>{v2Result}</pre>}
      </section>
    );
  }

  function renderCompare() {
    if (project === null) return null;
    const fmtDelta = (v: number | null) =>
      v === null ? "unsupported" : `${v >= 0 ? "+" : ""}${v.toFixed(4)}`;
    const changedOutcomes = compareResult?.comparison.outcomes.filter((o) => o.changed) ?? [];
    const changedItems = compareResult?.comparison.items.filter((i) => i.changed) ?? [];
    const transitions =
      compareResult?.assertions.filter(
        (a) => a.regressed || a.improved || a.became_unsupported || a.became_supported,
      ) ?? [];
    const deltaText = (entry: {
      probability_delta: number | null;
      expected_quantity_delta: number | null;
      unsupported: boolean;
      comparable: boolean;
      in_baseline: boolean;
      in_candidate: boolean;
    }) => {
      if (entry.unsupported) return "unsupported (exact unavailable)";
      if (!entry.comparable) {
        if (!entry.in_baseline) return "absent in baseline";
        if (!entry.in_candidate) return "absent in candidate";
        return "incomparable";
      }
      return `probability ${fmtDelta(entry.probability_delta)}, expected quantity ${fmtDelta(entry.expected_quantity_delta)} per attempt`;
    };
    return (
      <div>
        {baselineSnapshot === null ? (
          <div>
            <p className="muted">
              Capture the current project as the baseline, edit it, then compare the current
              configuration against that snapshot.
            </p>
            <button
              type="button"
              disabled={panelBusy}
              onClick={() => {
                captureBaseline();
                showInfo("Baseline captured.");
              }}
            >
              Capture current project as baseline
            </button>
          </div>
        ) : (
          <div>
            <div className="editor-form">
              <label>
                Baseline source
                <select
                  disabled={panelBusy}
                  value={
                    baselineSnapshot.reward_sources.find((s) => s.id === baselineSourceId)?.id ??
                    baselineSnapshot.reward_sources[0]?.id ??
                    ""
                  }
                  onChange={(e) => setBaselineSourceId(e.target.value)}
                >
                  {baselineSnapshot.reward_sources.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Candidate source
                <select
                  disabled={panelBusy}
                  value={simSource?.id ?? ""}
                  onChange={(e) => {
                    setSimSourceId(e.target.value);
                    setCompareResult(null);
                  }}
                >
                  {project.reward_sources.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                </select>
              </label>
              <button type="button" disabled={panelBusy} onClick={() => void runCompare()}>
                {panelBusy ? "Comparing…" : "Compare configurations"}
              </button>
              <button type="button" onClick={captureBaseline}>
                Recapture baseline
              </button>
            </div>
            {compareResult !== null && (
              <div>
                {changedOutcomes.length === 0 && changedItems.length === 0 && (
                  <p className="muted">No changes detected.</p>
                )}
                {compareResult !== null &&
                  compareResult.comparison.outcomes.some((o) => o.unsupported) && (
                    <p className="muted">
                      Some entries are exact-unsupported and cannot be compared.
                    </p>
                  )}
                {changedOutcomes.length > 0 && (
                  <>
                    <h3>Changed outcomes</h3>
                    <ul className="list">
                      {changedOutcomes.map((o) => (
                        <li key={o.outcome_id}>
                          {o.outcome_id}: {deltaText(o)}
                        </li>
                      ))}
                    </ul>
                  </>
                )}
                {changedItems.length > 0 && (
                  <>
                    <h3>Changed items</h3>
                    <ul className="list">
                      {changedItems.map((i) => (
                        <li key={i.item_id}>
                          {i.item_id}: {deltaText(i)}
                        </li>
                      ))}
                    </ul>
                  </>
                )}
                {transitions.length > 0 && (
                  <>
                    <h3>Assertion regressions</h3>
                    <ul className="list">
                      {transitions.map((a, i) => (
                        <li
                          key={i}
                          className={
                            a.regressed
                              ? "status-fail"
                              : a.became_unsupported
                                ? "status-unsupported"
                                : "status-pass"
                          }
                        >
                          {describeAssertion(a.assertion)} —{" "}
                          {a.regressed
                            ? "REGRESSED (pass → fail)"
                            : a.improved
                              ? "IMPROVED (fail → pass)"
                              : a.became_supported
                                ? "BECAME SUPPORTED"
                                : "BECAME UNSUPPORTED"}
                        </li>
                      ))}
                    </ul>
                  </>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    );
  }

  function exportReport() {
    if (project === null || simResult === null || runSourceId === null || runTable === null) {
      showError("Run a simulation first.");
      return;
    }
    try {
      const report = buildReport({
        project,
        sourceId: runSourceId,
        simulation: simResult,
        exact: exactResult,
        assertions: assertSourceId === runSourceId ? assertResults : null,
        table: runTable,
        comparison: compareResult,
      });
      downloadJson(`lootloop-report-${runSourceId}.json`, report);
      showInfo("Simulation report exported.");
    } catch (error) {
      showError(errorText(error));
    }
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
                  setAssertResults(null);
                  setCompareResult(null);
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
            <button type="button" onClick={exportReport}>
              Export report JSON
            </button>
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
        {renderPresetLoader()}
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
          <button type="button" onClick={() => void saveCurrentProject()}>
            Save project
          </button>
          <select
            aria-label="Saved projects"
            value={selectedSavedId}
            onChange={(e) => setSelectedSavedId(e.target.value)}
          >
            <option value="">No saved version selected</option>
            {savedProjects.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
          <button
            type="button"
            disabled={selectedSavedId === ""}
            onClick={() => void loadSavedProject()}
          >
            Load saved
          </button>
          <button
            type="button"
            disabled={selectedSavedId === ""}
            onClick={() => void deleteSavedProject()}
          >
            Delete saved
          </button>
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
    (activeId === "projects" ||
      activeId === "tables" ||
      activeId === "simulate" ||
      activeId === "assertions" ||
      activeId === "compare");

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
        {dirtyUnsaved && <span className="muted">Unsaved changes</span>}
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
          {activeId === "v2" && renderV2()}
          {showEditor && activeId === "projects" && renderProjects()}
          {showEditor && activeId === "tables" && renderTables()}
          {showEditor && activeId === "simulate" && renderSimulate()}
          {showEditor && activeId === "assertions" && renderAssertions()}
          {showEditor && activeId === "compare" && renderCompare()}
          {showEmptyState && activeId !== "v2" && (
            <section className="panel empty-state">
              <h2>{active.emptyTitle}</h2>
              <p>{active.emptyText}</p>
              {active.id === "projects" && renderPresetLoader()}
              <button type="button" onClick={sectionAction}>
                {active.id === "projects" ? "New project" : "Open a project"}
              </button>
            </section>
          )}
          {!showEmptyState && !showEditor && activeId !== "v2" && (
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
