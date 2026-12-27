# API Reference

The Sleep Manager provides a comprehensive REST API for managing sleep/wake cycles between machines. All endpoints return JSON responses and use standard HTTP status codes.

## Base URL

All API endpoints are relative to the base URL:

```text
http://{hostname}:51339
```

## Authentication

Most API endpoints require authentication using an API key header:

```text
X-API-Key: your-secure-api-key-here
```

The following endpoints do not require authentication:

- `GET /` - Welcome message
- `GET /health` - Health check

## Response Format

Responses are JSON, except `GET /`, which returns plain text. Each endpoint's response is described on its page. Error responses contain an `error` object (see [error types](errors.md)).

## HTTP Status Codes

- `200` — Success
- `401` — Unauthorized (missing or invalid API key)
- `404` — Not Found
- `500` — Internal Server Error

`GET /waker/suspend` also returns `200` when the waker can't reach the sleeper. Check `sleeper_status` in the [response](waker.md#get-wakersuspend).

## Pages

- [Sleeper endpoints](sleeper.md)
- [Waker endpoints](waker.md)
- [Error types](errors.md)
- [Usage examples](examples.md)
