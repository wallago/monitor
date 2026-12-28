import { type HostServices, notUp } from "../services";

/** How many of a machine's services are up, on its card; red while one is not. */
export function ServicesTag({ host }: { host: HostServices }) {
  const down = notUp(host);
  const total = host.services.length;
  return (
    <span
      className={down > 0 ? "services-tag down" : "services-tag"}
      title={down > 0 ? `${down} of its services not up` : "All its services are up"}
    >
      {total - down}/{total} services
    </span>
  );
}
