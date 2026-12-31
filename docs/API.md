# LootLoop v2 project format — field reference

A v2 project file is a JSON envelope:

```json
{ "schema_version": 2, "project": { ... } }
```

The machine-readable schema is printed by `lootloop-cli schema`
(source: `crates/lootloop-cli/assets/schema-v2.json`). This page lists
every field. Fields marked formula-or-value accept either a finite
number literal or a formula string (max 500 chars, nesting depth 32,
200 AST nodes); booleans and choice strings appear only inside
formula strings.

## project

| Field                                  | Type                                                                               | Notes                                                                                                                                              |
| -------------------------------------- | ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`, `name`                           | string                                                                             | required                                                                                                                                           |
| `items[]`                              | item                                                                               | see below                                                                                                                                          |
| `categories[]`                         | `{id, name}`                                                                       | grouping for items                                                                                                                                 |
| `variables[]`                          | variable                                                                           | see below                                                                                                                                          |
| `curves[]`                             | curve                                                                              | lookup tables usable in formulas                                                                                                                   |
| `sources[]`                            | source                                                                             | what gets rolled                                                                                                                                   |
| `profiles[]`                           | `{id, name, inputs}`                                                               | reusable input sets                                                                                                                                |
| `scenarios[]`                          | scenario                                                                           | runnable definitions                                                                                                                               |
| `assertions[]`                         | `{id, scenario_id, variable, stat?, percentile?, op, expected, tolerance?, seed?}` | bundled checks run by `lootloop-cli assert` without `--op`/`--expected`; `stat` defaults to `percentile` (50), `op` is `at-least`/`at-most`/`near` |
| `entity_defs[]` / `entity_instances[]` | entity type / instances                                                            | instance collections for aggregate variables (see entities)                                                                                        |

## item

`{id, name, category_id?, properties}`. Each property is exactly one
of `{literal: value}` or `{formula: "…"}`; formula properties are
evaluated in the current inputs/state context and may read variables
(not other properties).

## variable

`{id, name, label, role, kind, default?, formula?, options?,
updates?, reset_when?, reset_run_start?, min?, max?, unit?}`

- `id` must match `[A-Za-z_][A-Za-z0-9_]*` and not be a reserved word
  (`if`, `min`, `success`, … — see `RESERVED_NAMES` in core).
- `role`: `input` (scenario/profile set, may be swept), `derived`
  (formula only; `default` forbidden), `state` (initial value in
  `default`, persists across attempts in a run).
- `kind`: `number` | `boolean` | `choice` (string restricted to
  `options`; enforced for defaults and for scenario/profile values).
- `min`/`max`: optional bounds (formula-or-value) enforced on
  resolve; bound formulas may reference `input` variables only
  (not the variable itself, not state/derived/roll names).
- `unit`: optional unit label. `project.unit_defs[]`
  (`{id, base?, factor?}`) declares conversions to a base unit
  (1 unit = factor × base, chains allowed, cycles rejected).
  Derived-formula validation resolves operands to base units and
  rejects `+`/`-`/comparisons across different base dimensions
  (unknown/unitless is compatible with anything). Values stay
  plain numbers at runtime — author conversions explicitly in
  formulas (e.g. `seconds / 60`) using the declared factors.
- `updates` (state only): `[{on: "attempt"|"success"|"failure",
effect}]` applied after outcomes; `on: attempt` also fires on
  skipped attempts.
- `reset_run_start: true` reapplies the initial value at run start;
  `reset_when: "formula"` reapplies it at attempt start whenever the
  formula is true. Roll names are not available in either.

## curve

`{id, points: [{x, y}], interpolation: "step"|"linear"}`. Points must
have strictly increasing `x`. Referenced in formulas as `curve_id(x)`;
outside the range the end values are clamped. Step means "last point
with x ≤ given".

## formula language

Literals: decimal numbers, `true`/`false`, `"choice strings"`.
Operators: `+ - * / %`, `= != < <= > >=`, `and or not`, unary `-`,
parentheses. Functions: `if(cond, a, b)` (lazy), `min`, `max`,
`clamp(x, lo, hi)`, `floor`, `ceil`, `round` (half away from zero),
`abs`, `sqrt`, `pow`, `log` (natural), `log10`, `exp`, `sin`, `cos`,
`tan`, `asin`, `acos`, `atan`, `atan2(y, x)`, plus curve calls.
Entity traversal: `prop(instance_id, "property")` reads a property
of an instance (nested calls traverse references, e.g.
`prop(prop("w1", "store"), "capacity")`), `exists(instance_id)`
tests instance presence. Units: `convert(value, "from", "to")`
converts via declared unit definitions (same base dimension
required).
No loops, scripts, IO, or randomness inside formulas. Errors are
structured: unknown name, circular reference, type mismatch, divide
by zero, overflow/non-finite, and range violations (probabilities
outside [0,1] are rejected where consumed).

## source

`{id, name, kind, condition?, probability?, min?, max?, count?,
sides?, modifier?, dice_count?, dice_sides?, dice_modifier?, keep?,
keep_mode?, keep_count?, target?, draws?, draws_range?,
replacement?, outcomes[]}` — numeric fields are formula-or-value.

Kinds: `chance` (`probability`), `integer_range`/`decimal_range`
(`min`, `max`; integer ranges are inclusive), `normal` (`mean`,
`stddev`; Box–Muller), `poisson` (`mean` = λ; inter-arrival), and
`exponential` (`rate`; inverse-CDF), `geometric` (`probability`;
failures before first success), and `binomial` (`dice_count` trials,
`probability`) — the distribution kinds expose
`roll_value` and always-true `success`, like ranges; exact expected
roll value is mean / λ / 1÷rate, `dice` (`count`
1..100, `sides` ≥ 2, `modifier`, `keep: {mode, count}` or
`keep_mode`/`keep_count`, `target`), and the table kinds
`weighted_single`, `independent_rolls`, `multiple_weighted`
(`draws` or `draws_range`, `replacement`).

Optional `stream: "name"` gives the source an independent RNG
stream derived from (run seed, stream name, per-stream counter):
rolls for that source do not consume the shared stream, and
unrelated rolls elsewhere do not shift its sequence. Sources
without `stream` share the run's main stream in declaration order.

`condition` (formula, default true) gates the source per attempt;
a false condition is a skipped attempt (counts toward duration,
`on: attempt` updates still apply, no roll is consumed).

## outcome

`{id, enabled (default true), condition?, item_id?, weight?,
probability?, quantity?, effects[]}`

- Table kinds: `item_id` outcomes grant implicitly when selected;
  `weight` (weighted/multiple) or `probability` (independent,
  required) per v1 rules; `quantity` is a formula-or-value fixed
  amount or `{min, max}` formula range.
- Other kinds: outcomes fire when `condition` matches (default
  true); all matching outcomes apply. Effects within one outcome
  are transactional: if any effect fails, that outcome's state,
  inventory, and grant changes are rolled back and the run aborts
  with the error.

Read-only roll names in conditions/effect formulas, per kind
(availability is validated): `roll_value` (dice/range), `success`
(chance, dice with target, range, table), `critical_success` /
`critical_failure` (dice with target), `selected_outcome` (table
kinds). `roll_kept` is not implemented and is rejected.

## effect

Exactly one of:

- `{type: "add"|"subtract"|"multiply"|"set", variable, value}` —
  target must be a `state` variable.
- `{type: "grant_item", item, quantity}` — quantity is a
  formula-or-value amount or `{min, max}` formula range; must be a
  non-negative integer. Grants add to both `grants_total`
  (cumulative history) and the run's `inventory` (current holdings).
- `{type: "consume_item", item, quantity}` — decrements
  `inventory`; consuming more than held is an error.
- `{type: "sell_item", item, quantity, variable, value}` —
  decrements `inventory` by quantity (error if insufficient) and
  adds `quantity × value` to the target state variable; `value` is
  the per-unit price (formula-or-value).
- `{type: "sell_all_items", variable, prices: [{item, value}]}` —
  liquidates the full inventory of each listed item at its
  per-unit price (formula-or-value) into the target state
  variable and empties those items; unlisted items stay held.
- `{type: "transfer", from, to, amount}` — atomic move between two
  state variables; amount must be finite, ≥ 0, and ≤ source balance
  (both endpoints must be state variables).
- `{type: "cancel_event", id}` — removes a scheduled event by id
  (inside a scheduled run; cancellation is not rolled back with
  its outcome).
- `{type: "trigger_source", source}` — nested roll, depth ≤ 8;
  static trigger cycles are rejected at validation.

## scenario

`{id, name, source_id, profile_id?, inputs?, attempts?, hours?,
attempts_per_hour?, track_variable?, stop_conditions[]}`
(`attempts`, `hours`, `attempts_per_hour` are formula-or-value).

Optional `steps: [{source_id, attempts}]` turns the scenario into an
activity sequence: when present it overrides `source_id`/`attempts`,
state carries across steps, the template's stop conditions do not
apply per step, and the run result aggregates attempts/grants/samples
across steps. Exact queries report activity sequences as unsupported.

Optional `events: [{id, at, source_id, every?, max_fires?,
domain?}]` plus `clock_domain` on the scenario: an event with a
`domain` fires only when it equals the scenario's `clock_domain`
(domainless events always fire). Invariants are checked after
every committed event and after every attempt. Plus
`time_step` (default 1 per attempt) form a discrete-event clock:
time starts at 0 and advances by `time_step` after each attempt;
before an attempt, all events with `at <= now` fire in time order
(FIFO on ties) by attempting their source (grants/effects apply to
the run). `every` reschedules from the _scheduled_ time (no drift)
up to `max_fires` total fires. Events beyond the run's duration
never fire; events are not applied per activity step.

Effective duration is the minimum of all present duration fields
(`hours × attempts_per_hour` must be a non-negative integer).
Stop conditions end a run early: `{kind: "attempts", count}`,
`{kind: "level_reached", variable, value}` (≥, derived variables
resolve on read), `{kind: "item_obtained", item, quantity}`.
`track_variable` records that variable's numeric value after every
attempt (the sample series behind report statistics and charts).
`invariants: [{id, condition}]` are boolean formulas evaluated
after every attempt (after state updates, before stop conditions);
a false invariant aborts the run naming the invariant.
`track_variables: [names]` additionally tracks multiple series
(reported under `samples_multi` with count/mean/p50/p90 per
variable; series stay attempt-aligned). Reports carry a
`provenance` block (seed, streams used, engine version, attempts).
`track_events: true` additionally records a per-attempt trace
(attempt, source, success/skipped, grants; capped at 100,000
entries) in `run`/`report` output under `trace`.

## entities (collections)

`project.entity_defs[]` declares reusable entity types with typed
properties (`{id, kind, default}`); `project.entity_instances[]`
holds instances (`{id, def_id, values}` — omitted properties take
def defaults). A derived variable may replace `formula` with
`aggregate: {entity, property, op: sum|avg|min|max|count,
filter_property?, filter_value?}`: the aggregate computes over
instances of that def (optionally only those whose boolean filter
property is true, or whose reference/choice filter property equals
`filter_value`) and is then usable in any formula. A property with
`kind: "reference"` and `ref_def: "<entity def id>"` holds an
instance id (empty string = no reference); create/set validate the
target exists, and deleting a still-referenced instance is an
error naming a referrer. Instances are mutable during a run via effects (all transactional
with outcomes): `set_entity_property` / `add_entity_property`
{entity (instance id), property, value}, `create_entity`
{entity (new id), def_id, values} (deterministic; duplicate id or
unknown def/property is an error), and `delete_entity` {entity}
(access afterwards errors). Aggregates always read current
instance state. Validation checks defs, instances, property
kinds, and aggregate references.

## subsystems (contracts)

`project.subsystems[]` declares a scenario as a reusable subsystem
with an input contract: `{id, scenario_id, requires: [variable
ids]}`. Validation requires every named variable to exist with
role `input`. `lootloop-cli classify` reports
`CONTRACTS_VALID` separately from `CONFIG_VALID`.

## profile

`{id, name, inputs}` — starting input values referenced by
scenarios; scenario `inputs` override profile inputs, which
override variable defaults.

## Numerical policy

All arithmetic is IEEE-754 `f64`. Summary statistics use naive
in-order summation (declaration/attempt order — deterministic,
not Kahan-compensated); long accumulations may drift in the last
ulp, which is why comparisons use MC tolerances (§8 of the spec),
never bitwise equality on floats. Overflow, NaN, and infinities
are errors, never silently propagated: formula evaluation rejects
non-finite intermediates, effect results must stay finite, and
distribution parameters are range-validated. Division by zero is
a structured error. Rounding is round-half-away-from-zero
(`round`), applied only where authored — curves and formulas do
not round implicitly (round last).

## Collection semantics

Aggregates evaluate over a snapshot of the collection at the
moment of evaluation (effects earlier in the same outcome are
visible; effects later are not). There is no iterator construct,
so mutation-during-iteration cannot occur: creation order is
insertion order, deletion removes immediately, and aggregates are
order-independent for sum/avg/min/max/count except floating-point
summation follows insertion order (deterministic). Deleting a
referenced instance is rejected; deleting then recreating the
same id in one outcome is legal and later reads see the new
instance.

## Determinism contract

Guaranteed: same project file + same seed + same engine major
version + same platform ⇒ identical streams, traces, and results.
Not guaranteed bit-for-bit across platforms for transcendental
functions (libm last-ulp differences may flip a borderline roll).
Named streams are isolated: adding unrelated rolls (incl. plain
sources/events) never changes a named stream's sequence.
Scheduler order is (time, insertion sequence) — deterministic
across runs on any platform.

## Determinism and exactness

Same v2 file + same seed + same engine major version ⇒ identical
streams and results on the same platform (transcendental last-bit
results may vary across libm versions). Exact results are reported
only when no state variable is read by any formula/mechanic, there
are no trigger cycles, and dice enumeration stays within
1,000,000 combinations; otherwise queries return an explicit
unsupported result — never a simulated number labelled exact.
