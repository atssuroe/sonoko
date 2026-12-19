import { useQueryClient } from '@tanstack/react-query';
import moment from 'moment-timezone';
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useCommand, useExecuteCommand } from 'Commands/useCommands';
import CheckInput from 'Components/Form/CheckInput';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import TableRow from 'Components/Table/TableRow';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import { icons } from 'Helpers/Props';
import { useUiSettingsValues } from 'Settings/UI/useUiSettings';
import { CheckInputChanged } from 'typings/inputs';
import { isCommandExecuting } from 'Utilities/Command';
import formatDate from 'Utilities/Date/formatDate';
import formatDateTime from 'Utilities/Date/formatDateTime';
import formatTimeSpan from 'Utilities/Date/formatTimeSpan';
import translate from 'Utilities/String/translate';
import styles from './ScheduledTaskRow.module.css';

interface ScheduledTaskRowProps {
  id: number;
  taskName: string;
  name: string;
  interval: number;
  lastExecution: string;
  lastStartTime: string;
  lastDuration: string;
  nextExecution: string | null;
  // Sonoko: a task switched off keeps its interval and has no next run.
  enabled?: boolean;
  canDisable?: boolean;
}

function ScheduledTaskRow({
  id,
  taskName,
  name,
  interval,
  lastExecution,
  lastStartTime,
  lastDuration,
  nextExecution,
  enabled = true,
  canDisable = false,
}: ScheduledTaskRowProps) {
  const executeCommand = useExecuteCommand();
  const { showRelativeDates, longDateFormat, shortDateFormat, timeFormat } =
    useUiSettingsValues();
  const command = useCommand(taskName);
  const [time, setTime] = useState(Date.now());

  const runLabel = translate('RunTaskWithName', { name });
  const isQueued = !!(command && command.status === 'queued');
  const isExecuting = isCommandExecuting(command);
  const isDisabled = interval === 0 || !enabled || !nextExecution;
  const executeNow = !isDisabled && moment().isAfter(nextExecution);
  const hasNextExecutionTime = !isDisabled && !executeNow;
  const hasLastStartTime = moment(lastStartTime).isAfter('2010-01-01');

  const duration = useMemo(() => {
    return moment
      .duration(interval, 'minutes')
      .humanize()
      .replace(/^an?(?=\s)/, '1');
  }, [interval]);

  const { lastExecutionTime, nextExecutionTime } = useMemo(() => {
    const isDisabled = interval === 0;

    // Sonoko: a task that never ran has no last execution.
    if (!lastExecution) {
      return {
        lastExecutionTime: '-',
        nextExecutionTime: isDisabled ? '-' : moment(nextExecution).fromNow(),
      };
    }

    if (showRelativeDates && time) {
      return {
        lastExecutionTime: moment(lastExecution).fromNow(),
        nextExecutionTime: isDisabled ? '-' : moment(nextExecution).fromNow(),
      };
    }

    return {
      lastExecutionTime: formatDate(lastExecution, shortDateFormat),
      nextExecutionTime: isDisabled
        ? '-'
        : formatDate(nextExecution, shortDateFormat),
    };
  }, [
    time,
    interval,
    lastExecution,
    nextExecution,
    showRelativeDates,
    shortDateFormat,
  ]);

  // Sonoko: switching a task on or off keeps its interval.
  const queryClient = useQueryClient();
  const { mutate: saveTask, isPending: isSaving } = useApiMutation<
    unknown,
    { interval: number; enabled: boolean }
  >({
    path: `/system/task/${id}`,
    method: 'PUT',
    mutationOptions: {
      onSettled: () => {
        queryClient.invalidateQueries({ queryKey: ['/system/task'] });
      },
    },
  });

  const handleEnabledChange = useCallback(
    ({ value }: CheckInputChanged) => {
      saveTask({ interval, enabled: value });
    },
    [interval, saveTask]
  );

  const handleExecutePress = useCallback(() => {
    executeCommand({ name: taskName });
  }, [taskName, executeCommand]);

  useEffect(() => {
    const interval = setInterval(() => setTime(Date.now()), 1000);

    return () => {
      clearInterval(interval);
    };
  }, [setTime]);

  return (
    <TableRow>
      <TableRowCell>{name}</TableRowCell>
      <TableRowCell className={styles.interval}>
        {/* Sonoko: a task switched off keeps its interval; only an interval of 0 has none. */}
        {interval === 0 ? 'disabled' : duration}
      </TableRowCell>

      <TableRowCell
        className={styles.lastExecution}
        title={formatDateTime(lastExecution, longDateFormat, timeFormat)}
      >
        {lastExecutionTime}
      </TableRowCell>

      {hasLastStartTime ? (
        <TableRowCell className={styles.lastDuration} title={lastDuration}>
          {formatTimeSpan(lastDuration)}
        </TableRowCell>
      ) : (
        <TableRowCell className={styles.lastDuration}>-</TableRowCell>
      )}

      {isDisabled ? (
        <TableRowCell className={styles.nextExecution}>
          {translate('Disabled')}
        </TableRowCell>
      ) : null}

      {executeNow && isQueued ? (
        <TableRowCell className={styles.nextExecution}>queued</TableRowCell>
      ) : null}

      {executeNow && !isQueued ? (
        <TableRowCell className={styles.nextExecution}>now</TableRowCell>
      ) : null}

      {hasNextExecutionTime ? (
        <TableRowCell
          className={styles.nextExecution}
          title={formatDateTime(nextExecution, longDateFormat, timeFormat, {
            includeSeconds: true,
          })}
        >
          {nextExecutionTime}
        </TableRowCell>
      ) : null}

      <TableRowCell className={styles.enabled}>
        {canDisable ? (
          <CheckInput
            name={`task-${taskName}-enabled`}
            ariaLabel={translate('EnableTaskWithName', { name })}
            value={enabled}
            isDisabled={isSaving}
            onChange={handleEnabledChange}
          />
        ) : null}
      </TableRowCell>

      <TableRowCell className={styles.actions}>
        <SpinnerIconButton
          name={icons.REFRESH}
          spinningName={icons.REFRESH}
          title={runLabel}
          aria-label={runLabel}
          isSpinning={isExecuting}
          onPress={handleExecutePress}
        />
      </TableRowCell>
    </TableRow>
  );
}

export default ScheduledTaskRow;
