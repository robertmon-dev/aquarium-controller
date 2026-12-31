import { useT } from "@aquarium/i18n/use-locale";
import { ScreenMessage } from "@/components/molecules";
import { ApiDocs as ApiDocsView } from "@/components/organisms/ApiDocs/ApiDocs";
import { useDevice } from "@/providers/AppProviders";

export function ApiDocs() {
  const t = useT();
  const { transport, loading } = useDevice();

  if (loading)
    return <ScreenMessage loading>{t("apiDocs.loading")}</ScreenMessage>;

  return <ApiDocsView transport={transport} />;
}
