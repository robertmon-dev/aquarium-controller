import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  readAllIncidents,
  readIncidents,
  setIncidentStatus,
  type IncidentStatus,
} from "./incidents";

const REFRESH_MS = 30_000;
const incidentsKey = (base: string) => ["iron-vox", "incidents", base] as const;

export function useIncidents(base: string, options: { enabled: boolean } = { enabled: true }) {
  return useQuery({
    queryKey: incidentsKey(base),
    queryFn: ({ signal }) => readIncidents(base, signal),
    refetchInterval: REFRESH_MS,
    retry: false,
    enabled: options.enabled,
  });
}

export function useIncidentActions(
  base: string,
  ironVoxToken: string | undefined,
) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: incidentsKey(base) });
  const mark = useMutation({
    mutationFn: ({ id, status }: { id: number; status: IncidentStatus }) =>
      setIncidentStatus(base, id, status, ironVoxToken),
    onSettled: refresh,
  });
  const readAll = useMutation({
    mutationFn: () => readAllIncidents(base, ironVoxToken),
    onSettled: refresh,
  });
  return { mark, readAll };
}
