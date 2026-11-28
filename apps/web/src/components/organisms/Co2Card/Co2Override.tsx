import { useT } from "@aquarium/i18n/use-locale";
import {
  co2OverrideDurations,
  formatDuration,
  type Co2Control,
} from "@aquarium/view-model";
import { Button } from "@/components/atoms";
import { DurationPicker } from "@/components/molecules/DurationPicker/DurationPicker";

export function Co2Override({ control }: { control: Co2Control }) {
  const t = useT();

  return (
    <section className="co2__group">
      <h4 className="co2__label">{t("co2.override")}</h4>

      {control.remaining !== null ? (
        <p className="co2__countdown">
          {t("co2.overrideEndsIn", {
            remaining: formatDuration(control.remaining),
          })}
        </p>
      ) : null}

      <DurationPicker
        selected={control.duration}
        onSelect={control.setDuration}
        choices={co2OverrideDurations(t)}
      />

      <div className="co2__actions">
        <Button
          variant="primary"
          disabled={!control.canForceOn}
          onClick={control.forceOn}
        >
          {t("co2.forceOn")}
        </Button>
        <Button
          variant="outline"
          disabled={!control.canForceOff}
          onClick={control.forceOff}
        >
          {t("co2.forceOff")}
        </Button>
        {control.view.mode === "auto" ? null : (
          <Button
            variant="ghost"
            disabled={!control.canResume}
            onClick={control.resume}
          >
            {t("co2.resume")}
          </Button>
        )}
      </div>
    </section>
  );
}
