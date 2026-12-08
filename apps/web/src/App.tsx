import { useState } from "react";
import { NetworkStatus } from "./components/NetworkStatus";
import { ServerSetting } from "./components/ServerSetting";
import { inNativeApp, savedServer, saveServer } from "./server";

/** The page: a heading, where the server is, and the connection state of each network. */
export function App() {
  const [server, setServer] = useState(savedServer);
  // The native app has no server of its own: it shows the status once it knows one.
  const needsAddress = inNativeApp() && server === "";

  return (
    <main>
      <h1>web</h1>
      <ServerSetting
        server={server}
        open={needsAddress}
        onSave={(address) => setServer(saveServer(address))}
      />
      {needsAddress ? (
        <p role="status">Enter the server's address to see your networks.</p>
      ) : (
        <NetworkStatus server={server} />
      )}
    </main>
  );
}
