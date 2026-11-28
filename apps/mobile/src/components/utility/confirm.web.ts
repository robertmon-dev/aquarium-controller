import type { ConfirmRequest } from "./confirm-request";

export const confirmDestructive = ({
  title,
  message,
  onConfirm,
  onCancel,
}: ConfirmRequest): void => {
  if (window.confirm(`${title}\n\n${message}`)) onConfirm();
  else onCancel();
};
