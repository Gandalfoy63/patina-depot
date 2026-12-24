import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { BrowserRouter, Navigate, Route, Routes } from "react-router";
import { I18nProvider } from "./i18n/I18n";
import { ApiError, api, setCsrfToken } from "./lib/api";
import { keys } from "./lib/queries";
import { Challenges } from "./screens/Challenges";
import { ChatReports } from "./screens/ChatReports";
import { Dashboard } from "./screens/Dashboard";
import { Diagnostics } from "./screens/Diagnostics";
import { DiscordAccess } from "./screens/DiscordAccess";
import { Disks } from "./screens/disks/Disks";
import { Games } from "./screens/Games";
import { Imports } from "./screens/Imports";
import { Requests } from "./screens/Requests";
import { SetupReports } from "./screens/SetupReports";
import { Shell } from "./screens/Shell";
import { SignIn } from "./screens/SignIn";
import { Storage } from "./screens/Storage";
import { Settings } from "./screens/settings/Settings";
import { Users } from "./screens/Users";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      // A refused session is an answer, not a failure to retry.
      retry: (count, error) =>
        !(error instanceof ApiError && error.code === "unauthorized") && count < 2,
    },
  },
});

/** Signed-in pages, or the sign-in form when the session is missing or over. */
function Gate() {
  const session = useQuery({
    queryKey: keys.session,
    queryFn: async () => {
      try {
        const current = await api.session();
        setCsrfToken(current.csrf_token);
        return current;
      } catch (error) {
        if (error instanceof ApiError && error.code === "unauthorized") {
          setCsrfToken(null);
          return null;
        }
        throw error;
      }
    },
    staleTime: Number.POSITIVE_INFINITY,
  });
  if (session.isPending) return <div className="h-full bg-canvas" aria-busy />;
  if (session.isError || !session.data) return <SignIn error={session.error} />;
  return (
    <Routes>
      <Route element={<Shell username={session.data.username} />}>
        <Route index element={<Dashboard />} />
        <Route path="games" element={<Games />} />
        <Route path="imports" element={<Imports />} />
        <Route path="disks" element={<Disks />} />
        <Route path="users" element={<Users />} />
        <Route path="requests" element={<Requests />} />
        <Route path="setup-reports" element={<SetupReports />} />
        <Route path="chat-reports" element={<ChatReports />} />
        <Route path="challenges" element={<Challenges />} />
        <Route path="discord" element={<DiscordAccess />} />
        <Route path="storage" element={<Storage />} />
        <Route path="diagnostics" element={<Diagnostics />} />
        <Route path="settings/:section?" element={<Settings />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  );
}

export function App() {
  return (
    <I18nProvider>
      <QueryClientProvider client={queryClient}>
        <BrowserRouter basename="/admin">
          <Gate />
        </BrowserRouter>
      </QueryClientProvider>
    </I18nProvider>
  );
}
