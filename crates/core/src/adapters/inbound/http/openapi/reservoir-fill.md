Start a manual fill. The controller returns the first refusal that applies, in this order:

| Condition | Status | Body |
|---|---|---|
| a fill is already running | 409 | `a barrel fill is already running` |
| stored fault | 423 | `the barrel fill is locked by a fault; clear it with DELETE /api/reservoir/fault` |
| wet leak sensor | 423 | `the leak sensor is wet` |
| watchdog unavailable | 423 | `the controller watchdog is not supervising the barrel` |
| levels unavailable | 423 | `barrel level readings are unavailable` |
| uncertain inlet output | 423 | `the other inlet valve may still be open` |
| full or faulty full sensor | 423 | `the barrel is full` |
| water change running | 423 | `a water change is running; the barrel fills after it` |
| TDS target set and no fresh reading in 30 s | 423 | `no fresh TDS reading for the target` |
| start marker write failed | 503 | `the fill could not be recorded` |
