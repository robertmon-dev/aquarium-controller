Force an output on or off. ON needs `duration_s` (1-600 s); an OFF override without a duration lasts until cleared or rebooted. The controller returns the first refusal that applies, in this order:

| Condition | Status | Body |
|---|---|---|
| ON without a duration | 400 | `an ON override needs duration_s` |
| duration outside 1-600 s | 400 | `an override lasts 1 to 600 s` |
| ON during a fill | 409 | `a barrel fill is running; cancel it before overriding` |
| ON with a stored fault, a wet leak sensor, missing supervision or unavailable levels | 423 | the same reason as for a manual fill |
| inlet ON with uncertain output or the other inlet forced on | 423 | `the other inlet valve may still be open` |
| inlet ON when full | 423 | `the barrel is full` |
| inlet ON during a water change | 423 | `a water change is running; the barrel fills after it` |
| inlet ON during its rest period | 423 | `the inlet is resting after a long run` |
| mixer ON when empty | 423 | `the barrel is empty, the mixer would run dry` |
