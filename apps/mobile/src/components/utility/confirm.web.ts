import type { ConfirmRequest } from "./confirm-request";

export const confirm = ({
  title,
  message,
  onConfirm,
  onCancel,
}: ConfirmRequest): void => {
  if (window.confirm(`${title}\n\n${message}`)) onConfirm();
  else onCancel();
};
