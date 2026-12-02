self.addEventListener("push", (event) => {
  const notification = event.data?.json();
  if (!notification?.body) return;
  event.waitUntil(self.registration.showNotification("Iron Vox", { body: notification.body }));
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(self.clients.openWindow("/"));
});
