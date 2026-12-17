// Sonoko: path maps (bible, "Path mapping"): a remote prefix, as Shoko or a download client sees a path, to the
// local prefix Sonoko sees. The server checks each with real paths before saving.
import ModelBase from 'App/ModelBase';
import {
  useDeleteProvider,
  useManageProviderSettings,
  useProviderSettings,
} from 'Settings/useProviderSettings';

export type PathMapService = 'shoko' | 'downloadClient';

export interface PathMapModel extends ModelBase {
  service: PathMapService;
  downloadClientId: number | null;
  remotePath: string;
  localPath: string;
  checkedAt: string | null;
}

const PATH = '/pathmap';

export const newPathMap = (
  service: PathMapService,
  downloadClientId: number | null
): PathMapModel => ({
  id: 0,
  service,
  downloadClientId,
  remotePath: '',
  localPath: '',
  checkedAt: null,
});

export const usePathMaps = () => {
  return useProviderSettings<PathMapModel>({ path: PATH });
};

export const useManagePathMap = (id: number, defaults: PathMapModel) => {
  return useManageProviderSettings<PathMapModel>(id, defaults, PATH);
};

export const useDeletePathMap = (id: number) => {
  const result = useDeleteProvider<PathMapModel>(id, PATH);

  return { ...result, deletePathMap: result.deleteProvider };
};
