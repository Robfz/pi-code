import { API_ERROR_STATUS, type ApiErrorCode, type ApiErrorDetails } from "@pi-code/protocol";

/**
 * Contract error codes plus two server-internal ones: `not_found` (no such route) and
 * `internal` (unexpected failures).
 */
type ErrorCode = ApiErrorCode | "not_found" | "internal";

export interface ErrorEnvelope {
  error: { code: ErrorCode; message: string } & Partial<ApiErrorDetails[keyof ApiErrorDetails]>;
}

/** The details argument a code takes: its `ApiErrorDetails`, none for the other codes. */
type DetailsArgs<C extends ErrorCode> = C extends keyof ApiErrorDetails
  ? [details: ApiErrorDetails[C]]
  : [];

const STATUS_BY_CODE: Record<ErrorCode, number> = {
  ...API_ERROR_STATUS,
  not_found: 404,
  internal: 500,
};

/** An error with a contract error code; the HTTP layer renders it as the error envelope. */
export class ApiError<C extends ErrorCode = ErrorCode> extends Error {
  readonly code: C;
  private readonly details: DetailsArgs<C>;

  constructor(code: C, message: string, ...details: DetailsArgs<C>) {
    super(message);
    this.name = "ApiError";
    this.code = code;
    this.details = details;
  }

  get status(): number {
    return STATUS_BY_CODE[this.code];
  }

  toJSON(): ErrorEnvelope {
    return { error: { ...this.details[0], code: this.code, message: this.message } };
  }
}

export function errorEnvelope(code: ErrorCode, message: string): ErrorEnvelope {
  return { error: { code, message } };
}

export function isApiError(e: unknown, code?: ErrorCode): e is ApiError {
  return e instanceof ApiError && (code === undefined || e.code === code);
}
