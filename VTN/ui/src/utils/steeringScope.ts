/**
 * Whom a steering action is for: the whole fleet, the VENs carrying one tag, or VENs ticked one
 * by one. It is one value, so the picker, the URL, the objective, the target, the advisor and a
 * published event all read the same choice.
 *
 * A tag is a target a VEN object carries besides its own name (OpenADR 3.1 lets the business
 * logic grant a VEN targets; the BFF's `ven_targets.rs` sets and reads them). An event targeted
 * at the tag reaches exactly its VENs through the VTN's own matching, so a VEN tagged later is
 * reached too.
 */
export type SteeringScope =
  | { kind: "fleet" }
  | { kind: "tag"; tag: string }
  | { kind: "vens"; vens: string[] };

/** A VEN as the scope reads it: its name and its targets (its own name and its tags). */
export type TaggedVen = { venName: string; targets: string[] };

export const WHOLE_FLEET: SteeringScope = { kind: "fleet" };

/** VENs ticked one by one; none ticked is the whole fleet, the OpenADR reading of no targets. */
export function vensScope(vens: string[]): SteeringScope {
  return vens.length === 0 ? WHOLE_FLEET : { kind: "vens", vens };
}

/** A VEN's tags: its targets other than its own name. */
export function tagsOf(ven: TaggedVen): string[] {
  return ven.targets.filter((t) => t !== ven.venName);
}

/** Every tag the fleet carries, sorted, each once. */
export function fleetTags(vens: TaggedVen[]): string[] {
  return [...new Set(vens.flatMap(tagsOf))].sort();
}

/** The targets an event for this scope carries: none for the whole fleet. */
export function scopeTargets(scope: SteeringScope): string[] {
  if (scope.kind === "fleet") return [];
  return scope.kind === "tag" ? [scope.tag] : scope.vens;
}

/**
 * The VENs of the scope by name, for the parts that take a VEN list (objective, target, advisor).
 * Empty means every VEN, as those parts read it.
 */
export function scopeVens(scope: SteeringScope, vens: TaggedVen[]): string[] {
  if (scope.kind === "fleet") return [];
  if (scope.kind === "vens") return scope.vens;
  return vens.filter((v) => tagsOf(v).includes(scope.tag)).map((v) => v.venName);
}

/** Tick or untick one VEN: from a tag, the tag's VENs become the ticked ones first. */
export function toggleVen(scope: SteeringScope, ven: string, vens: TaggedVen[]): SteeringScope {
  const ticked = scopeVens(scope, vens);
  return vensScope(ticked.includes(ven) ? ticked.filter((v) => v !== ven) : [...ticked, ven]);
}

/** Who the scope reaches, in words. */
export function scopeLabel(scope: SteeringScope, vens: TaggedVen[]): string {
  if (scope.kind === "fleet") return `Whole fleet: all ${vens.length} VENs`;
  const n = scopeVens(scope, vens).length;
  if (scope.kind === "tag") return `Tag ${scope.tag}: ${n} VEN${n === 1 ? "" : "s"}`;
  return `${n} of ${vens.length} VENs`;
}

/** The scope as a URL query value: absent for the whole fleet, `tag:<tag>`, or the VEN names. */
export function formatScope(scope: SteeringScope): string | null {
  if (scope.kind === "fleet") return null;
  return scope.kind === "tag" ? `tag:${scope.tag}` : scope.vens.join(",");
}

/** The scope from its URL query value; anything unreadable is the whole fleet. */
export function parseScope(value: string | null): SteeringScope {
  if (!value) return WHOLE_FLEET;
  if (value.startsWith("tag:")) {
    const tag = value.slice(4);
    return tag ? { kind: "tag", tag } : WHOLE_FLEET;
  }
  return vensScope(value.split(",").filter((v) => v !== ""));
}

/**
 * The fleet the picker offers: the VENs the live feed knows, each with the targets its VEN object
 * carries on the VTN (its own name when the VTN has no object by that name).
 */
export function fleetWithTags(
  names: string[],
  objects: { venName: string | null; targets?: string[] | null }[],
): TaggedVen[] {
  const byName = new Map(taggedVens(objects).map((v) => [v.venName, v]));
  return names.map((n) => byName.get(n) ?? { venName: n, targets: [n] });
}

/** The VENs as the scope reads them, from the VTN's VEN objects. */
export function taggedVens(vens: { venName: string | null; targets?: string[] | null }[]): TaggedVen[] {
  return vens
    .filter((v): v is { venName: string; targets?: string[] | null } => !!v.venName)
    .map((v) => ({ venName: v.venName, targets: v.targets ?? [v.venName] }));
}
