import type { DeviceConfig } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { Settings } from "lucide-react";
import { lazy, Suspense, useState } from "react";
import { useNavigate } from "react-router-dom";
import { Alert, Button } from "@/components/atoms";
import { ScreenMessage } from "@/components/molecules";
import { LoadBoundary } from "./LoadBoundary";
import "./ApiDocs.scss";

const loadSwagger = () => import("./SwaggerView");

export function ApiDocs({ device }: { device: DeviceConfig | null }) {
  const t = useT();
  const navigate = useNavigate();
  const [SwaggerView, setSwaggerView] = useState(() => lazy(loadSwagger));

  return (
    <div className="api-docs">
      {device ? null : (
        <Alert
          variant="info"
          action={
            <Button variant="secondary" onClick={() => navigate("/settings")}>
              <Settings size={16} />
              {t("errors.openSettings")}
            </Button>
          }
        >
          {t("apiDocs.noDevice")}
        </Alert>
      )}

      <LoadBoundary
        onRetry={() => setSwaggerView(() => lazy(loadSwagger))}
        fallback={(retry) => (
          <div className="api-docs__failed">
            <ScreenMessage>{t("apiDocs.loadFailed")}</ScreenMessage>
            <Button variant="secondary" onClick={retry}>
              {t("apiDocs.retry")}
            </Button>
          </div>
        )}
      >
        <Suspense
          fallback={
            <ScreenMessage loading>{t("apiDocs.loading")}</ScreenMessage>
          }
        >
          <div className="api-docs__swagger">
            <SwaggerView device={device} />
          </div>
        </Suspense>
      </LoadBoundary>
    </div>
  );
}
