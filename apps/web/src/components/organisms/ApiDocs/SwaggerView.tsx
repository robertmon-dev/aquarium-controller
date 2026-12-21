import type { Transport } from "@aquarium/api-client";
import spec from "@aquarium/api-client/openapi.json";
import { useMemo, type ComponentProps } from "react";
import SwaggerUI from "swagger-ui-react";
import "swagger-ui-react/swagger-ui.css";
import { swaggerConfig } from "./swagger-config";

type Interceptors = Required<
  Pick<
    ComponentProps<typeof SwaggerUI>,
    "requestInterceptor" | "responseInterceptor"
  >
>;

export default function SwaggerView({
  transport,
}: {
  transport: Transport | null;
}) {
  const config = useMemo(() => swaggerConfig(spec, transport), [transport]);
  const { requestInterceptor, responseInterceptor } =
    config as unknown as Interceptors;

  return (
    <SwaggerUI
      spec={config.spec}
      requestInterceptor={requestInterceptor}
      responseInterceptor={responseInterceptor}
      supportedSubmitMethods={config.supportedSubmitMethods}
    />
  );
}
