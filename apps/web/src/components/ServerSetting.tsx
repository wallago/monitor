import { type FormEvent, useState } from "react";

/** Props of {@link ServerSetting}. */
interface ServerSettingProps {
  /** The saved address, or "" for the page's own origin. */
  server: string;
  /** Starts open with no way to cancel, for when the app can't work without an address. */
  open: boolean;
  /** Called with the address the user saves. */
  onSave: (address: string) => void;
}

/** Where the app reaches the server: the page's own origin, or an address saved here. */
export function ServerSetting({ server, open, onSave }: ServerSettingProps) {
  const [editing, setEditing] = useState(open);
  const [address, setAddress] = useState(server);

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onSave(address.trim());
    setEditing(false);
  };

  return (
    <div className="server">
      <button type="button" onClick={() => setEditing(true)}>
        Server: {server === "" ? "this site" : server}
      </button>
      {editing && (
        <div className="backdrop">
          <form className="dialog" role="dialog" aria-label="Server" onSubmit={submit}>
            <h2>Server</h2>
            <label>
              Server address
              <input
                type="url"
                inputMode="url"
                placeholder={open ? "http://10.100.0.1:3000" : "this site"}
                required={open}
                value={address}
                onChange={(event) => setAddress(event.target.value)}
              />
            </label>
            <div className="buttons">
              <span className="grow" />
              {!open && (
                <button
                  type="button"
                  onClick={() => {
                    setAddress(server);
                    setEditing(false);
                  }}
                >
                  Cancel
                </button>
              )}
              <button type="submit" className="primary">
                Save
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
