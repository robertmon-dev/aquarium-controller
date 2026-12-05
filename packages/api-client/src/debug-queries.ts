import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
  type UseMutationResult,
  type UseQueryResult,
} from "@tanstack/react-query";
import type { DeviceConfig, RgbwId } from "./config";
import {
  createDebugClient,
  type DebugClient,
  type DebugSwitchTarget,
} from "./debug-client";
import type { DebugStateDto } from "./generated";
import { queryKeys } from "./query-keys";
import type { Transport } from "./transport";

export const debugStateOptions = (transport: Transport, enabled: boolean) =>
  queryOptions({
    queryKey: queryKeys.debug(transport.device),
    queryFn: () => createDebugClient(transport).state(),
    enabled,
    refetchInterval: enabled ? 1_000 : false,
    staleTime: 0,
  });

export function useDebugState(
  transport: Transport,
  options: { enabled: boolean },
): UseQueryResult<DebugStateDto> {
  return useQuery(debugStateOptions(transport, options.enabled));
}

export async function cacheDebugState(
  queryClient: QueryClient,
  device: DeviceConfig,
  state: DebugStateDto,
): Promise<void> {
  const queryKey = queryKeys.debug(device);

  await queryClient.cancelQueries({ queryKey });
  queryClient.setQueryData(queryKey, state);
}

function useDebugMutation<V>(
  transport: Transport,
  run: (client: DebugClient, variables: V) => Promise<DebugStateDto>,
): UseMutationResult<DebugStateDto, Error, V> {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (variables: V) => run(createDebugClient(transport), variables),
    onSuccess: (state) =>
      cacheDebugState(queryClient, transport.device, state),
  });
}

export const useSetDebugSwitch = (transport: Transport) =>
  useDebugMutation<{ target: DebugSwitchTarget; on: boolean }>(
    transport,
    (client, { target, on }) => client.setSwitch(target, on),
  );

export const useSetDebugDuty = (transport: Transport) =>
  useDebugMutation<{ channel: RgbwId; dutyPercent: number }>(
    transport,
    (client, { channel, dutyPercent }) => client.setDuty(channel, dutyPercent),
  );

export const useDebugAllOff = (transport: Transport) =>
  useDebugMutation<void>(transport, (client) => client.allOff());

export const useSetDebugInterlocks = (transport: Transport) =>
  useDebugMutation<boolean>(transport, (client, enabled) =>
    client.setInterlocks(enabled),
  );
