import type { DeviceConfig } from "@aquarium/api-client";
import spec from "@aquarium/api-client/openapi.json";
import { useMemo } from "react";
import SwaggerUI from "swagger-ui-react";
import "swagger-ui-react/swagger-ui.css";
import { swaggerConfig } from "./swagger-config";

export default function SwaggerView({
  device,
}: {
  device: DeviceConfig | null;
}) {
  const config = useMemo(() => swaggerConfig(spec, device), [device]);

  return (
    <SwaggerUI
      spec={config.spec}
      requestInterceptor={config.requestInterceptor}
      supportedSubmitMethods={config.supportedSubmitMethods}
    />
  );
}
