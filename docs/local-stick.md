# Local sticks

A local stick is a USB drive emulator on your own network that ZigZag Studio sends designs to directly, with no account and no cloud. This page is the protocol: any firmware that speaks it works with **Send to Machine → Use a local connection**.

The open-source [Embroidery Connect](https://github.com/deantonious/embroidery-connect) firmware for ESP32-S3 boards is one implementation.

## Connect a stick in Studio

1. Plug the stick into the machine. If it isn't on your Wi-Fi yet, join its setup network on your phone and choose your 2.4 GHz network.
2. In **Send to Machine**, choose **Use a local connection**, then follow **Wi-Fi → Address → Pair**.
3. Enter the stick's address (find it in your router's list of devices), then press the stick's button once. Studio asks the stick for its status every 2 seconds, for up to 2 minutes, until a code appears. It then checks the code with a file listing and remembers the stick.

You can also type the access code instead of pressing the button. Added sticks are listed in **Settings → Local Connection**, with their USB state, their files, and a way to remove them.

## Protocol

Plain HTTP at the address you enter (port 80 unless it names another). Bodies are JSON unless noted. Studio gives up on a status request after 4 seconds.

### `GET /api/status`

No authentication. Returns:

| Field | Meaning |
| --- | --- |
| `hostname` | Network name of the stick. |
| `name` | Optional display name. Studio prefers it to `hostname`. |
| `usbHost` | `true` while a machine has the drive mounted. |
| `busy` | `true` while the stick is writing and can't take a file. |
| `board` | Board identifier, for display. |
| `code` | 8 digits, present only while a pairing window is open or in setup mode. |

The pairing window opens when the stick's button is pressed and lasts 120 seconds.

### `GET /api/files`

Send the access code in the `X-Access-Code` header. Returns:

```json
{ "total": 8388608, "free": 8000000, "files": [{ "path": "EMB/Embf/rose.jef", "size": 4096 }], "truncated": false }
```

`total` and `free` are bytes. `truncated` is optional and `true` when the list is cut short. The stick may take the drive away from the machine briefly to read it.

### `POST /files?path=<url-encoded path>`

Raw file bytes as the body, with a `Content-Length` header (no chunked encoding), and the `X-Access-Code` header. Answer `201` only after the stick has written and verified the file.

| Status | Meaning |
| --- | --- |
| 201 | Saved. |
| 400 | Bad path. |
| 401 | Wrong access code. |
| 409 | Name already exists. Studio tries `Name-2` to `Name-9` before it gives up. |
| 413 | File too large. |
| 503 | Busy. |
| 507 | No room left. |

### `DELETE /files?path=<url-encoded path>`

With the `X-Access-Code` header. Answer `204`. Studio counts `404` as success.

## Folders

Studio sends `.jef` files to `EMB/Embf/` and every other format to the drive root. The stick should create missing folders.

## After a change

The machine only reads the drive's file list when it is mounted. After a change, the stick should hand the drive back, for example by re-enumerating USB, so the machine sees the new file without being unplugged.

## Security

The connection is plain HTTP on your local network, and anyone on it can read `/api/status`. The access code is stored in Studio's local `wlan.json`, the same file that holds Brother host settings. Use a local stick only on a network you trust.
