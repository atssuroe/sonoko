// Sonoko: System > Status > Services. A row for every service Sonoko works with (Shoko, Jellyfin, Shokofin,
// Prowlarr, each download client), healthy or not, as the Check Health task last found them. Check Now checks them
// again at once.
import React, { useCallback } from 'react';
import FieldSet from 'Components/FieldSet';
import Icon from 'Components/Icon';
import Link from 'Components/Link/Link';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import Column from 'Components/Table/Column';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import TableRow from 'Components/Table/TableRow';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { icons, kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import styles from './Services.module.css';

type ServiceState = 'ok' | 'disabled' | 'notConfigured' | 'warning' | 'error';

interface Issue {
  level: ServiceState;
  message: string;
}

interface ServiceStatus {
  service: string;
  name: string;
  state: ServiceState;
  version: string | null;
  message: string;
  issues: Issue[];
  details: string[];
  settings: string;
}

interface ServicesResponse {
  checkedAt: string;
  services: ServiceStatus[];
}

const serviceLabels: Record<string, string> = {
  shoko: 'Shoko',
  jellyfin: 'Jellyfin',
  shokofin: 'Shokofin',
  prowlarr: 'Prowlarr',
  sabnzbd: 'SABnzbd',
  qbittorrent: 'qBittorrent',
};

const columns: Column[] = [
  { className: styles.status, name: 'state', label: '', isVisible: true },
  {
    name: 'service',
    label: () => translate('ServicesService'),
    isVisible: true,
  },
  {
    name: 'version',
    label: () => translate('Version'),
    isVisible: true,
  },
  {
    name: 'message',
    label: () => translate('Status'),
    isVisible: true,
  },
];

function StateIcon({ state }: { state: ServiceState }) {
  switch (state) {
    case 'ok':
      return (
        <Icon
          name={icons.CHECK}
          kind={kinds.SUCCESS}
          title={translate('ServicesOk')}
        />
      );
    case 'warning':
      return (
        <Icon
          name={icons.WARNING}
          kind={kinds.WARNING}
          title={translate('ServicesWarning')}
        />
      );
    case 'error':
      return (
        <Icon
          name={icons.DANGER}
          kind={kinds.DANGER}
          title={translate('ServicesError')}
        />
      );
    case 'disabled':
      return (
        <Icon
          name={icons.CIRCLE}
          kind={kinds.DISABLED}
          title={translate('ServicesDisabled')}
        />
      );
    default:
      return (
        <Icon
          name={icons.UNKNOWN}
          kind={kinds.DISABLED}
          title={translate('ServicesNotConfigured')}
        />
      );
  }
}

function Services() {
  const { data, isFetched, isFetching, isLoading, refetch } =
    useApiQuery<ServicesResponse>({ path: '/system/services' });

  const { mutate: checkNow, isPending: isChecking } = useApiMutation<
    ServicesResponse,
    void
  >({
    path: '/system/services/check',
    method: 'POST',
    mutationOptions: {
      onSuccess: () => {
        refetch();
      },
    },
  });

  const handleCheckNow = useCallback(() => {
    checkNow();
  }, [checkNow]);

  return (
    <FieldSet
      legend={
        <div className={styles.legend}>
          {translate('Services')}

          {isFetching && !isFetched ? (
            <LoadingIndicator className={styles.loading} size={20} />
          ) : null}

          <SpinnerIconButton
            className={styles.checkNow}
            name={icons.REFRESH}
            title={translate('ServicesCheckNow')}
            isSpinning={isChecking}
            onPress={handleCheckNow}
          />
        </div>
      }
    >
      {isLoading ? <LoadingIndicator /> : null}

      {data ? (
        <>
          <Table columns={columns}>
            <TableBody>
              {data.services.map((service, index) => {
                const label = serviceLabels[service.service] ?? service.name;

                return (
                  <TableRow key={`${service.service}${index}`}>
                    <TableRowCell>
                      <StateIcon state={service.state} />
                    </TableRowCell>

                    <TableRowCell>
                      <Link to={service.settings} className={styles.link}>
                        {service.name}
                      </Link>
                      {label === service.name ? null : (
                        <div className={styles.kind}>{label}</div>
                      )}
                    </TableRowCell>

                    <TableRowCell>{service.version ?? ''}</TableRowCell>

                    <TableRowCell>
                      <div className={styles[service.state]}>
                        {service.message}
                      </div>
                      {service.issues.length > 1 ? (
                        <ul className={styles.list}>
                          {service.issues.slice(1).map((issue) => (
                            <li
                              key={issue.message}
                              className={styles[issue.level]}
                            >
                              {issue.message}
                            </li>
                          ))}
                        </ul>
                      ) : null}
                      {service.details.length ? (
                        <ul className={styles.details}>
                          {service.details.map((detail) => (
                            <li key={detail}>{detail}</li>
                          ))}
                        </ul>
                      ) : null}
                    </TableRowCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>

          <div className={styles.checkedAt}>
            {translate('ServicesCheckedAt', {
              time: new Date(data.checkedAt).toLocaleString(),
            })}
          </div>
        </>
      ) : null}
    </FieldSet>
  );
}

export default Services;
