// Sonoko: the path maps of Shoko, or of the download clients.
import React, { useCallback, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import Icon from 'Components/Icon';
import IconButton from 'Components/Link/IconButton';
import Link from 'Components/Link/Link';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import PageSectionContent from 'Components/Page/PageSectionContent';
import { icons, kinds } from 'Helpers/Props';
import { useDownloadClients } from 'Settings/DownloadClients/DownloadClients/useDownloadClients';
import translate from 'Utilities/String/translate';
import EditPathMapModal from './EditPathMapModal';
import {
  PathMapModel,
  PathMapService,
  useDeletePathMap,
  usePathMaps,
} from './usePathMaps';
import styles from './PathMaps.module.css';

interface PathMapRowProps {
  pathMap: PathMapModel;
  clientName?: string;
}

function PathMapRow({ pathMap, clientName }: PathMapRowProps) {
  const { id, service, remotePath, localPath, checkedAt } = pathMap;
  const { deletePathMap } = useDeletePathMap(id);
  const [isEditOpen, setIsEditOpen] = useState(false);
  const [isDeleteOpen, setIsDeleteOpen] = useState(false);

  const handleEditPress = useCallback(() => setIsEditOpen(true), []);
  const handleEditClose = useCallback(() => setIsEditOpen(false), []);
  const handleDeletePress = useCallback(() => {
    setIsEditOpen(false);
    setIsDeleteOpen(true);
  }, []);
  const handleDeleteClose = useCallback(() => setIsDeleteOpen(false), []);
  const handleConfirmDelete = useCallback(() => {
    deletePathMap();
  }, [deletePathMap]);

  return (
    <div className={styles.pathMap}>
      {service === 'downloadClient' ? (
        <div className={styles.client}>{clientName ?? '-'}</div>
      ) : null}
      <div className={styles.path}>{remotePath}</div>
      <div className={styles.path}>{localPath}</div>
      <div className={styles.checked}>
        {checkedAt ? (
          <Icon
            name={icons.CHECK}
            kind={kinds.SUCCESS}
            title={translate('PathMapChecked')}
          />
        ) : (
          <Icon
            name={icons.WARNING}
            kind={kinds.WARNING}
            title={translate('PathMapNotChecked')}
          />
        )}
      </div>

      <div className={styles.actions}>
        <IconButton
          name={icons.EDIT}
          aria-label={translate('EditPathMap')}
          title={translate('EditPathMap')}
          onPress={handleEditPress}
        />
      </div>

      <EditPathMapModal
        id={id}
        service={service}
        isOpen={isEditOpen}
        onModalClose={handleEditClose}
        onDeletePress={handleDeletePress}
      />

      <ConfirmModal
        isOpen={isDeleteOpen}
        kind={kinds.DANGER}
        title={translate('DeletePathMap')}
        message={translate('DeletePathMapMessageText', {
          remotePath,
          localPath,
        })}
        confirmLabel={translate('Delete')}
        onConfirm={handleConfirmDelete}
        onCancel={handleDeleteClose}
      />
    </div>
  );
}

interface PathMapsProps {
  service: PathMapService;
}

function PathMaps({ service }: PathMapsProps) {
  const { isFetching, isFetched, error, data } = usePathMaps();
  const { data: clients } = useDownloadClients();
  const [isAddOpen, setIsAddOpen] = useState(false);

  const handleAddPress = useCallback(() => setIsAddOpen(true), []);
  const handleAddClose = useCallback(() => setIsAddOpen(false), []);

  const maps = data.filter((pathMap) => pathMap.service === service);
  const isShoko = service === 'shoko';
  const canAdd = isShoko || clients.length > 0;

  return (
    <FieldSet
      legend={translate('PathMaps')}
      caption={
        isShoko
          ? translate('PathMapsShokoCaption')
          : translate('PathMapsClientCaption')
      }
    >
      <PageSectionContent
        errorMessage={translate('PathMapsLoadError')}
        error={error}
        isFetching={isFetching}
        isPopulated={isFetched}
      >
        <Alert kind={kinds.INFO}>{translate('PathMapsInfo')}</Alert>

        {maps.length ? (
          <div className={styles.header}>
            {isShoko ? null : (
              <div className={styles.client}>{translate('DownloadClient')}</div>
            )}
            <div className={styles.path}>{translate('RemotePath')}</div>
            <div className={styles.path}>{translate('LocalPath')}</div>
          </div>
        ) : null}

        <div>
          {maps.map((pathMap) => (
            <PathMapRow
              key={pathMap.id}
              pathMap={pathMap}
              clientName={
                clients.find((client) => client.id === pathMap.downloadClientId)
                  ?.name
              }
            />
          ))}
        </div>

        {canAdd ? (
          <Link className={styles.addRow} onPress={handleAddPress}>
            <Icon name={icons.ADD} size={12} />
            {translate('AddPathMap')}
          </Link>
        ) : (
          <div className={styles.hint}>{translate('PathMapNeedsClient')}</div>
        )}

        <EditPathMapModal
          service={service}
          isOpen={isAddOpen}
          onModalClose={handleAddClose}
        />
      </PageSectionContent>
    </FieldSet>
  );
}

export default PathMaps;
