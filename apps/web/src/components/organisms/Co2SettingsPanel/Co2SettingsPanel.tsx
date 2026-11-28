import {
  useCo2Settings,
  usePatchCo2Settings,
  type Transport,
} from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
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
import { useEffect, useMemo } from "react";
import { useForm } from "react-hook-form";
import { Alert, Button, Card, Input } from "@/components/atoms";
import "./Co2SettingsPanel.scss";

const fieldError = (message: string | undefined) =>
  message ? { error: message } : {};

export function Co2SettingsPanel({ transport }: { transport: Transport }) {
  const t = useT();
  const settings = useCo2Settings(transport);
  const save = usePatchCo2Settings(transport);

  const schema = useMemo(
    () => co2SettingsFormSchema(co2SettingsFormMessages(t)),
    [t],
  );

  const {
    register,
    handleSubmit,
    reset,
    formState: { errors },
  } = useForm<Co2SettingsFormValues, unknown, ParsedCo2SettingsForm>({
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
      <form
        className="co2-settings"
        onSubmit={(event) => void onSave(event)}
        noValidate
      >
        <h3 className="co2-settings__title">{t("co2.settings.title")}</h3>

        {settings.isError ? (
          <Alert variant="warning">{t("co2.settings.loadFailed")}</Alert>
        ) : null}

        <div className="co2-settings__row">
          <Input
            label={t("co2.settings.openBeforeSunrise")}
            inputMode="numeric"
            fullWidth
            helperText={t("co2.settings.offsetHelper")}
            {...register("openBeforeSunriseMin")}
            {...fieldError(errors.openBeforeSunriseMin?.message)}
          />
          <Input
            label={t("co2.settings.closeBeforeSunset")}
            inputMode="numeric"
            fullWidth
            helperText={t("co2.settings.offsetHelper")}
            {...register("closeBeforeSunsetMin")}
            {...fieldError(errors.closeBeforeSunsetMin?.message)}
          />
        </div>

        <div className="co2-settings__row">
          <Input
            label={t("co2.settings.phFloor")}
            inputMode="decimal"
            fullWidth
            helperText={t("co2.settings.phFloorHelper")}
            {...register("phFloor")}
            {...fieldError(errors.phFloor?.message)}
          />
          <Input
            label={t("co2.settings.phTrip")}
            inputMode="numeric"
            fullWidth
            helperText={t("co2.settings.phTripHelper")}
            {...register("phTripS")}
            {...fieldError(errors.phTripS?.message)}
          />
        </div>

        {save.isError ? (
          <Alert variant="danger" title={t("co2.settings.saveFailed")}>
            {describeCo2Failure(save.error, t)}
          </Alert>
        ) : null}

        {save.isSuccess ? (
          <Alert variant="success">{t("co2.settings.saved")}</Alert>
        ) : null}

        <div className="co2-settings__footer">
          <Button
            type="submit"
            variant="primary"
            disabled={!settings.data || save.isPending}
          >
            {t("co2.settings.save")}
          </Button>
        </div>
      </form>
    </Card>
  );
}
