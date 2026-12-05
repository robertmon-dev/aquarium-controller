import { useT } from "@aquarium/i18n/use-locale";
import { useLocation, useNavigate } from "react-router-dom";
import { Alert, Button } from "@/components/atoms";

export function DebugBanner() {
  const t = useT();
  const navigate = useNavigate();
  const { pathname } = useLocation();

  return (
    <Alert
      variant="warning"
      title={t("debug.bannerTitle")}
      action={
        pathname === "/debug" ? null : (
          <Button
            variant="warning"
            size="sm"
            onClick={() => void navigate("/debug")}
          >
            {t("debug.open")}
          </Button>
        )
      }
    >
      {t("debug.banner")}
    </Alert>
  );
}
