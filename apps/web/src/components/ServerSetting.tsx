import { type FormEvent, useState } from "react";

/** Props of {@link ServerSetting}. */
interface ServerSettingProps {
  /** The saved address, or "" for the page's own origin. */
  server: string;
  /** Starts open, for when the app can't work without an address. */
  open: boolean;
  /** Called with the address the user saves. */
  onSave: (address: string) => void;
}

/** Where the app reaches the server: the page's own origin, or an address saved here. */
export function ServerSetting({ server, open, onSave }: ServerSettingProps) {
  const [address, setAddress] = useState(server);

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onSave(address);
  };

  return (
    <details className="server" open={open}>
      <summary>Server: {server === "" ? "this site" : server}</summary>
      <form onSubmit={submit}>
        <label>
          Server address
          <input
            type="url"
            inputMode="url"
            placeholder="http://10.100.0.1:3000"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
          />
        </label>
        <button type="submit">Save</button>
      </form>
    </details>
  );
}
