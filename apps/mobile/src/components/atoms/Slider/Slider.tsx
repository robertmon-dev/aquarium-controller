import { cardStyles, sliderStyles } from "@aquarium/theme";
import CommunitySlider from "@react-native-community/slider";
import { useState, type ReactNode } from "react";
import { Text, View } from "react-native";
import { formatPercent } from "@aquarium/view-model";
import type { SliderProps } from "./types";

export type { SliderProps } from "./types";

export const Slider = ({
  label,
  value,
  onCommit,
  minimumValue = 0,
  maximumValue = 100,
  step = 1,
  disabled = false,
  accessibilityHint,
}: SliderProps): ReactNode => {
  const [dragging, setDragging] = useState(value);
  const [seen, setSeen] = useState(value);

  if (value !== seen) {
    setSeen(value);
    setDragging(value);
  }

  return (
    <View>
      <View style={sliderStyles.label}>
        <Text style={cardStyles.sectionLabel}>{label}</Text>
        <Text style={cardStyles.sectionLabel}>
          {formatPercent(Math.round(dragging))}
        </Text>
      </View>
      <CommunitySlider
        style={sliderStyles.track}
        value={value}
        minimumValue={minimumValue}
        maximumValue={maximumValue}
        step={step}
        disabled={disabled}
        accessibilityLabel={label}
        accessibilityHint={accessibilityHint}
        minimumTrackTintColor={sliderStyles.minimumTrackTintColor}
        maximumTrackTintColor={sliderStyles.maximumTrackTintColor}
        thumbTintColor={sliderStyles.thumbTintColor}
        onValueChange={setDragging}
        onSlidingComplete={onCommit}
      />
    </View>
  );
};
