// Sonoko: helpers for the connection settings pages (Shoko, Prowlarr, the Sonarr import).
import { useMutation } from '@tanstack/react-query';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';

/** The server's words for a failure: `{message}`, or Sonarr's list of validation failures. */
export function apiErrorText(error: ApiError | null | undefined) {
  if (!error) {
    return '';
  }

  const body = error.statusBody as unknown;

  if (Array.isArray(body)) {
    return body
      .map((failure: { errorMessage?: string }) => failure.errorMessage)
      .filter(Boolean)
      .join(' ');
  }

  if (body && typeof body === 'object' && 'message' in body) {
    return String((body as { message: unknown }).message);
  }

  return error.message;
}

/** POSTs a body to a path, such as `/config/shoko/test`, and keeps the answer. */
export function usePostJson<TBody, TResult>(path: string) {
  const { mutate, data, error, isPending, reset } = useMutation<
    TResult,
    ApiError,
    TBody
  >({
    mutationFn: (body) =>
      fetchJson<TResult, TBody>({
        path: getQueryPath(path),
        method: 'POST',
        body,
        headers: {
          'X-Api-Key': window.Sonoko.apiKey,
          'X-Sonoko-Client': 'Sonoko',
        },
      }),
  });

  return { post: mutate, result: data, error, isPending, reset };
}
