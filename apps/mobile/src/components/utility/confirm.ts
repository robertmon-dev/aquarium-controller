import { Alert } from "react-native";
import type { ConfirmRequest } from "./confirm-request";

export const confirm = ({
  title,
  message,
  confirmText,
  cancelText,
  destructive,
  onConfirm,
  onCancel,
}: ConfirmRequest): void => {
  Alert.alert(title, message, [
    { text: cancelText, style: "cancel", onPress: onCancel },
    {
      text: confirmText,
      style: destructive === true ? "destructive" : "default",
      onPress: onConfirm,
    },
  ]);
};
