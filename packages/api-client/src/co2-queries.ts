import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
  type UseMutationResult,
  type UseQueryResult,
} from "@tanstack/react-query";
import { createClient, type DeviceClient } from "./client";
import type { DeviceConfig } from "./config";
import type {
  Co2Settings,
  Co2SettingsPatch,
  Co2StatusDto,
  SetCo2LockRequest,
  SetCo2OverrideRequest,
} from "./generated";
import { queryKeys } from "./query-keys";
import type { Transport } from "./transport";

export function useCo2Status(
  transport: Transport,
  options: { enabled: boolean } = { enabled: true },
): UseQueryResult<Co2StatusDto> {
  return useQuery({
    queryKey: queryKeys.co2(transport.device),
    queryFn: () => createClient(transport).co2(),
    enabled: options.enabled,
  });
}

export function useCo2Settings(
  transport: Transport,
): UseQueryResult<Co2Settings> {
  return useQuery({
    queryKey: queryKeys.co2Settings(transport.device),
    queryFn: () => createClient(transport).co2Settings(),
  });
}

export function usePatchCo2Settings(
  transport: Transport,
): UseMutationResult<Co2Settings, Error, Co2SettingsPatch> {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (body: Co2SettingsPatch) =>
      createClient(transport).patchCo2Settings(body),
    onSuccess: (applied) => {
      queryClient.setQueryData(
        queryKeys.co2Settings(transport.device),
        applied,
      );
      void queryClient.invalidateQueries({
        queryKey: queryKeys.co2(transport.device),
      });
    },
  });
}

export async function cacheCo2Status(
  queryClient: QueryClient,
  device: DeviceConfig,
  status: Co2StatusDto,
): Promise<void> {
  const queryKey = queryKeys.co2(device);

  await queryClient.cancelQueries({ queryKey });
  queryClient.setQueryData(queryKey, status);
}

function useCo2StatusMutation<V>(
  transport: Transport,
  run: (client: DeviceClient, variables: V) => Promise<Co2StatusDto>,
): UseMutationResult<Co2StatusDto, Error, V> {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (variables: V) => run(createClient(transport), variables),
    onSuccess: (status) =>
      cacheCo2Status(queryClient, transport.device, status),
  });
}

export const useSetCo2Override = (transport: Transport) =>
  useCo2StatusMutation<SetCo2OverrideRequest>(transport, (client, body) =>
    client.setCo2Override(body),
  );

export const useSetCo2Lock = (transport: Transport) =>
  useCo2StatusMutation<SetCo2LockRequest>(transport, (client, body) =>
    client.setCo2Lock(body),
  );

export const useClearCo2PhLatch = (transport: Transport) =>
  useCo2StatusMutation<void>(transport, (client) => client.clearCo2PhLatch());

export function useClearCo2Override(
  transport: Transport,
): UseMutationResult<void, Error, void> {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => createClient(transport).clearCo2Override(),
    onSuccess: () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.co2(transport.device),
      }),
  });
}
