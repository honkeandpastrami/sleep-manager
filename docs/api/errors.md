# Error Types

Errors are returned as JSON with a matching HTTP status code:

```json
{
    "error": {
        "type": "SystemCommandError",
        "message": "Wake command failed",
        "details": {
            "command": "/usr/sbin/etherwake xx:xx:xx:xx:xx:xx",
            "return_code": 1,
            "stderr": "[redacted]"
        }
    }
}
```

| `type` | Status | Meaning |
|---|---|---|
| `SleepManagerError` | 401 | The API key is missing or invalid. |
| `NotFound` | 404 | The URL doesn't exist, or belongs to the other role. It has no `details`. |
| `ConfigurationError` | 500 | A configuration key is missing. |
| `SystemCommandError` | 500 | A system command failed. `details` has `command`, `return_code` and `stderr`. |
| `UnexpectedError` | 500 | Anything else. The cause is only in the server's log. |

MAC addresses and `stderr` are redacted in `details`.
