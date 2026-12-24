import { HttpInterceptorFn } from '@angular/common/http';

function generateRequestId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `req-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

export const requestIdInterceptor: HttpInterceptorFn = (req, next) => {
  if (req.headers.has('x-request-id')) {
    return next(req);
  }
  return next(req.clone({ setHeaders: { 'x-request-id': generateRequestId() } }));
};
