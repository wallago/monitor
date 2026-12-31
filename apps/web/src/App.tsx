import { useState } from "react";
import { NetworkStatus } from "./components/NetworkStatus";
import { ServerSetting } from "./components/ServerSetting";
import { inNativeApp, savedServer, saveServer } from "./server";

/**
 * The app: a header, the networks and their devices (a device's resources a
 * swipe away in its pane), and where the server is.
 */
export function App() {
  const [server, setServer] = useState(savedServer);
  // The native app has no server of its own: it shows the status once it knows one.
  const needsAddress = inNativeApp() && server === "";

  const settings = (
    <ServerSetting
      server={server}
      open={needsAddress}
      onSave={(address) => setServer(saveServer(address))}
    />
  );
  return (
    <>
      <header>
        <h1>Monitor</h1>
      </header>
      <main>
        {needsAddress ? (
          <p role="status" className="empty">
            Enter the server's address to see your networks.
          </p>
        ) : (
          <NetworkStatus key={server} server={server} settings={settings} />
        )}
        {needsAddress && settings}
      </main>
    </>
  );
}
