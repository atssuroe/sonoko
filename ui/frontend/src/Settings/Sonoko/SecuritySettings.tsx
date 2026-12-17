// Sonoko: Settings > General > Security: the account, whether local addresses must sign in, and the API key.
import { useMutation, useQueryClient } from '@tanstack/react-query';
import React, { useCallback, useEffect, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { inputTypes, kinds } from 'Helpers/Props';
import { apiErrorText, usePostJson } from 'Settings/Shoko/connection';
import { InputChanged } from 'typings/inputs';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
import translate from 'Utilities/String/translate';
import styles from './GeneralSettings.module.css';

interface AuthModel {
  authenticationMethod: string;
  authenticationRequired: 'enabled' | 'disabledForLocalAddresses';
  username: string;
  hasAccount: boolean;
}

interface AuthChange {
  authenticationRequired?: string;
  username?: string;
  currentPassword?: string;
  password?: string;
}

const PATH = '/config/auth';

const requiredOptions = [
  {
    key: 'enabled',
    get value() {
      return translate('Enabled');
    },
  },
  {
    key: 'disabledForLocalAddresses',
    get value() {
      return translate('DisabledForLocalAddresses');
    },
  },
];

function ignoreChange() {
  // The API key is shown, not edited.
}

function SecuritySettings() {
  const queryClient = useQueryClient();
  const { data } = useApiQuery<AuthModel>({ path: PATH });

  const [required, setRequired] = useState('enabled');
  const [username, setUsername] = useState('');
  const [currentPassword, setCurrentPassword] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [problem, setProblem] = useState('');
  const [isConfirmOpen, setIsConfirmOpen] = useState(false);

  useEffect(() => {
    if (data) {
      setRequired(data.authenticationRequired);
      setUsername(data.username);
    }
  }, [data]);

  const save = useMutation<AuthModel, ApiError, AuthChange>({
    mutationFn: (body) =>
      fetchJson<AuthModel, AuthChange>({
        path: getQueryPath(PATH),
        method: 'PUT',
        body,
        headers: {
          'X-Api-Key': window.Sonoko.apiKey,
          'X-Sonoko-Client': 'Sonoko',
        },
      }),
    onSuccess: (updated) => {
      queryClient.setQueryData([PATH], updated);
      setCurrentPassword('');
      setPassword('');
      setConfirm('');
    },
  });

  const regenerate = usePostJson<Record<string, never>, { apiKey: string }>(
    '/config/auth/apikey'
  );

  useEffect(() => {
    if (regenerate.result) {
      // The page holds the old key: load it again with the new one.
      window.location.reload();
    }
  }, [regenerate.result]);

  const handleRequiredChange = useCallback(
    ({ value }: InputChanged<string>) => setRequired(value),
    []
  );
  const handleUsernameChange = useCallback(
    ({ value }: InputChanged<string>) => setUsername(value),
    []
  );
  const handleCurrentChange = useCallback(
    ({ value }: InputChanged<string>) => setCurrentPassword(value),
    []
  );
  const handlePasswordChange = useCallback(
    ({ value }: InputChanged<string>) => setPassword(value),
    []
  );
  const handleConfirmChange = useCallback(
    ({ value }: InputChanged<string>) => setConfirm(value),
    []
  );

  const handleSavePress = useCallback(() => {
    if (password !== confirm) {
      setProblem(translate('PasswordsDiffer'));
      return;
    }

    setProblem('');
    save.mutate({
      authenticationRequired: required,
      username,
      currentPassword,
      password: password || undefined,
    });
  }, [save, required, username, currentPassword, password, confirm]);

  const handleRegeneratePress = useCallback(() => setIsConfirmOpen(true), []);
  const handleRegenerateCancel = useCallback(() => setIsConfirmOpen(false), []);
  const handleRegenerateConfirm = useCallback(() => {
    setIsConfirmOpen(false);
    regenerate.post({});
  }, [regenerate]);

  const changingAccount =
    !!data &&
    data.hasAccount &&
    (password !== '' || username.trim() !== data.username);

  return (
    <FieldSet legend={translate('Security')}>
      <FormRow>
        <FormLabel>{translate('AuthenticationRequired')}</FormLabel>
        <FormInputHelpText text={translate('SonokoAuthRequiredHelpText')} />
        <FormInput
          type={inputTypes.SELECT}
          name="authenticationRequired"
          value={required}
          values={requiredOptions}
          onChange={handleRequiredChange}
        />
      </FormRow>

      <FormRow>
        <FormLabel>{translate('Username')}</FormLabel>
        <FormInput
          type={inputTypes.TEXT}
          name="username"
          value={username}
          onChange={handleUsernameChange}
        />
      </FormRow>

      {changingAccount ? (
        <FormRow>
          <FormLabel>{translate('CurrentPassword')}</FormLabel>
          <FormInput
            type={inputTypes.PASSWORD}
            name="currentPassword"
            value={currentPassword}
            onChange={handleCurrentChange}
          />
        </FormRow>
      ) : null}

      <FormRow>
        <FormLabel>{translate('NewPassword')}</FormLabel>
        <FormInputHelpText text={translate('SonokoNewPasswordHelpText')} />
        <FormInput
          type={inputTypes.PASSWORD}
          name="newPassword"
          value={password}
          onChange={handlePasswordChange}
        />
      </FormRow>

      <FormRow>
        <FormLabel>{translate('ConfirmPassword')}</FormLabel>
        <FormInput
          type={inputTypes.PASSWORD}
          name="confirmPassword"
          value={confirm}
          onChange={handleConfirmChange}
        />
      </FormRow>

      {problem || save.error ? (
        <Alert kind={kinds.DANGER}>{problem || apiErrorText(save.error)}</Alert>
      ) : null}

      {save.isSuccess && !save.isPending ? (
        <Alert kind={kinds.SUCCESS}>{translate('SecuritySaved')}</Alert>
      ) : null}

      <SpinnerButton
        kind={kinds.PRIMARY}
        isSpinning={save.isPending}
        onPress={handleSavePress}
      >
        {translate('Save')}
      </SpinnerButton>

      <div className={styles.backupRow}>
        <FormRow>
          <FormLabel>{translate('ApiKey')}</FormLabel>
          <FormInputHelpText text={translate('SonokoApiKeyHelpText')} />
          <FormInput
            type={inputTypes.TEXT}
            name="apiKey"
            value={window.Sonoko.apiKey}
            readOnly={true}
            onChange={ignoreChange}
          />
        </FormRow>

        <Button kind={kinds.DANGER} onPress={handleRegeneratePress}>
          {translate('RegenerateApiKey')}
        </Button>
      </div>

      <ConfirmModal
        isOpen={isConfirmOpen}
        kind={kinds.DANGER}
        title={translate('RegenerateApiKey')}
        message={translate('SonokoRegenerateApiKeyMessage')}
        confirmLabel={translate('Regenerate')}
        onConfirm={handleRegenerateConfirm}
        onCancel={handleRegenerateCancel}
      />
    </FieldSet>
  );
}

export default SecuritySettings;
