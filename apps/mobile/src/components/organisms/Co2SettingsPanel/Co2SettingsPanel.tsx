import {
  useCo2Settings,
  usePatchCo2Settings,
  type Transport,
} from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import {
  co2SettingsFormMessages,
  co2SettingsFormSchema,
  describeCo2Failure,
  EMPTY_CO2_SETTINGS_FORM,
  toCo2SettingsFormValues,
  toCo2SettingsPatch,
  type Co2SettingsFormValues,
  type ParsedCo2SettingsForm,
} from "@aquarium/view-model";
import { zodResolver } from "@hookform/resolvers/zod";
import { useEffect, useMemo, type ReactNode } from "react";
import { useForm } from "react-hook-form";
import { View } from "react-native";
import { Alert, Button, Card, TextDisplay } from "@/components/atoms";
import { FormField } from "@/components/molecules";
import { useT } from "@/i18n/use-locale";

export const Co2SettingsPanel = ({
  transport,
}: {
  transport: Transport;
}): ReactNode => {
  const t = useT();
  const settings = useCo2Settings(transport);
  const save = usePatchCo2Settings(transport);

  const schema = useMemo(
    () => co2SettingsFormSchema(co2SettingsFormMessages(t)),
    [t],
  );

  const { control, handleSubmit, reset } = useForm<
    Co2SettingsFormValues,
    unknown,
    ParsedCo2SettingsForm
  >({
    resolver: zodResolver(schema),
    defaultValues: EMPTY_CO2_SETTINGS_FORM,
  });

  useEffect(() => {
    if (settings.data) reset(toCo2SettingsFormValues(settings.data));
  }, [settings.data, reset]);

  const onSave = handleSubmit((values) => {
    if (!settings.data) return;
    save.mutate(toCo2SettingsPatch(values, settings.data));
  });

  return (
    <Card variant="outlined" padding="md" width="full">
      <View style={{ gap: spacing.sm }}>
        <TextDisplay label={t("co2.settings.title")} fullWidth>
          {t("co2.settings.offsetHelper")}
        </TextDisplay>

        {settings.isError ? (
          <Alert variant="warning">{t("co2.settings.loadFailed")}</Alert>
        ) : null}

        <FormField
          control={control}
          name="openBeforeSunriseMin"
          label={t("co2.settings.openBeforeSunrise")}
          keyboardType="number-pad"
        />

        <FormField
          control={control}
          name="closeBeforeSunsetMin"
          label={t("co2.settings.closeBeforeSunset")}
          keyboardType="number-pad"
        />

        <FormField
          control={control}
          name="phFloor"
          label={t("co2.settings.phFloor")}
          helperText={t("co2.settings.phFloorHelper")}
          keyboardType="decimal-pad"
        />

        <FormField
          control={control}
          name="phTripS"
          label={t("co2.settings.phTrip")}
          helperText={t("co2.settings.phTripHelper")}
          keyboardType="number-pad"
        />

        {save.isError ? (
          <Alert variant="danger" title={t("co2.settings.saveFailed")}>
            {describeCo2Failure(save.error, t)}
          </Alert>
        ) : null}

        {save.isSuccess ? (
          <Alert variant="success">{t("co2.settings.saved")}</Alert>
        ) : null}

        <Button
          variant="primary"
          fullWidth
          isLoading={save.isPending}
          disabled={!settings.data}
          onPress={() => void onSave()}
        >
          {t("co2.settings.save")}
        </Button>
      </View>
    </Card>
  );
};
