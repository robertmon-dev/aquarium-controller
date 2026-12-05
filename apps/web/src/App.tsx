import { useRunMode } from "@aquarium/view-model";
import { BrowserRouter, Route, Routes } from "react-router-dom";
import { ToastContainer } from "react-toastify";
import { Layout } from "@/components/templates/Layout/Layout";
import { Dashboard } from "@/pages/Dashboard";
import { Debug } from "@/pages/Debug";
import { History } from "@/pages/History";
import { Notifications } from "@/pages/Notifications";
import { Lighting } from "@/pages/Lighting";
import { Settings } from "@/pages/Settings";
import { ApiDocs } from "@/pages/ApiDocs";
import { ErrorPage } from "@/pages/Error/Error";
import { AppProviders, useDevice } from "@/providers/AppProviders";
import "react-toastify/dist/ReactToastify.css";

export function App() {
  return (
    <AppProviders>
      <BrowserRouter>
        <Layout>
          <AppRoutes />
        </Layout>
      </BrowserRouter>
      <ToastContainer position="bottom-right" autoClose={4000} limit={4} theme="dark" />
    </AppProviders>
  );
}

function AppRoutes() {
  const { transport, loading } = useDevice();
  const runMode = useRunMode(transport);
  const debugRoute = loading || runMode !== "normal";

  return (
    <Routes>
      <Route path="/" element={<Dashboard />} />
      <Route path="/lighting" element={<Lighting />} />
      <Route path="/history" element={<History />} />
      <Route path="/notifications" element={<Notifications />} />
      <Route path="/settings" element={<Settings />} />
      {debugRoute ? <Route path="/debug" element={<Debug />} /> : null}
      <Route path="/docs" element={<ApiDocs />} />
      <Route path="*" element={<ErrorPage code="not-found" />} />
    </Routes>
  );
}
