import { HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { catchError, finalize, throwError, timeout } from 'rxjs';
import { RequestStore } from '../../state/requests/request.store';

export const trackingAndTimeoutInterceptor: HttpInterceptorFn = (req, next) => {
  const store = inject(RequestStore);
  const reqId = req.headers.get('x-request-id') ?? `req-${Date.now()}`;
  const startedAt = Date.now();

  store.start({
    id: reqId,
    method: req.method,
    url: req.urlWithParams,
    timestamp: new Date().toISOString(),
  });

  let finalStatus: number | 'error' = 200;
  let errorMsg: string | undefined;

  return next(req).pipe(
    timeout(15000),
    catchError((err) => {
      finalStatus = typeof err?.status === 'number' ? err.status : 'error';
      errorMsg = err?.message ?? 'Request failed';
      return throwError(() => err);
    }),
    finalize(() => {
      store.finish(reqId, finalStatus, Date.now() - startedAt, errorMsg);
    }),
  );
};
