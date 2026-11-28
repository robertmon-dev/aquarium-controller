import { Alert } from "react-native";
import type { ConfirmRequest } from "./confirm-request";

export const confirmDestructive = ({
  title,
  message,
  confirmText,
  cancelText,
  onConfirm,
  onCancel,
}: ConfirmRequest): void => {
  Alert.alert(title, message, [
    { text: cancelText, style: "cancel", onPress: onCancel },
    { text: confirmText, style: "destructive", onPress: onConfirm },
  ]);
};
