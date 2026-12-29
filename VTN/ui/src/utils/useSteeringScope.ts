import { useSearchParams } from "react-router-dom";
import { useVens } from "../api/hooks";
import {
  fleetWithTags,
  formatScope,
  parseScope,
  scopeLabel,
  scopeTargets,
  scopeVens,
  type SteeringScope,
} from "./steeringScope";

/** Whom an event goes to: its targets, and the same in words. */
export type Audience = { targets: string[]; label: string };

/**
 * The page's steering scope, kept in the URL (`?scope=`) so a reload or a shared link keeps it,
 * with what the parts of a page read from it: the fleet with its tags (from the VTN's VEN
 * objects), the chosen VENs by name (empty: every VEN) and the audience a published event gets.
 * The Steering and Tariff pages both use it.
 */
export function useSteeringScope(liveVens: string[]) {
  const [params, setParams] = useSearchParams();
  const venObjects = useVens();
  const scope = parseScope(params.get("scope"));
  const setScope = (next: SteeringScope) => {
    const value = formatScope(next);
    const nextParams = new URLSearchParams(params);
    if (value === null) nextParams.delete("scope");
    else nextParams.set("scope", value);
    setParams(nextParams, { replace: true });
  };
  const tagged = fleetWithTags(liveVens, venObjects.data ?? []);
  const audience: Audience = { targets: scopeTargets(scope), label: scopeLabel(scope, tagged) };
  return { scope, setScope, tagged, selected: scopeVens(scope, tagged), audience };
}
