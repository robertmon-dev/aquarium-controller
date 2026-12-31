import {
  setRandomSource,
  type DeviceConfig,
  type Transport,
} from "@aquarium/api-client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import * as Crypto from "expo-crypto";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { useFocusReset } from "@/components/utility/focus-reset";
import { watchAppFocus } from "@/components/utility/query-focus";
import { deviceFetch } from "@/device/transport";
import { loadDevice, saveDevice } from "@/device/store";
import { LocaleProvider } from "@/i18n/use-locale";

const queryClient = new QueryClient();

setRandomSource((length) => Crypto.getRandomBytes(length));

watchAppFocus();

interface DeviceContextValue {
  device: DeviceConfig | null;
  transport: Transport | null;
  setDevice: (device: DeviceConfig) => Promise<void>;
  loading: boolean;
}

const DeviceContext = createContext<DeviceContextValue | null>(null);

export const AppProviders = ({
  children,
}: {
  children: ReactNode;
}): ReactNode => {
  const [device, setDeviceState] = useState<DeviceConfig | null>(null);
  const [loading, setLoading] = useState(true);

  useFocusReset();

  useEffect(() => {
    loadDevice()
      .then(setDeviceState)
      .finally(() => setLoading(false));
  }, []);

  const value = useMemo<DeviceContextValue>(
    () => ({
      device,
      transport: device ? { device, fetchImpl: deviceFetch } : null,
      setDevice: async (next) => {
        await saveDevice(next);
        setDeviceState(next);
      },
      loading,
    }),
    [device, loading],
  );

  return (
    <QueryClientProvider client={queryClient}>
      <LocaleProvider>
        <DeviceContext.Provider value={value}>
          {children}
        </DeviceContext.Provider>
      </LocaleProvider>
    </QueryClientProvider>
  );
};

export const useDevice = (): DeviceContextValue => {
  const value = useContext(DeviceContext);
  if (!value) throw new Error("useDevice must be used inside AppProviders");
  return value;
};
