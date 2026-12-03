import { NetworkStatus } from "./components/NetworkStatus";

/** The page: a heading and the connection state of each network. */
export function App() {
  return (
    <main>
      <h1>web</h1>
      <NetworkStatus />
    </main>
  );
}
