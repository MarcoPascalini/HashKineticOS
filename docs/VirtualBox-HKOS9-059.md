# Patch 059
PCnet transmit demand retains START in CSR0 (TDMD | STRT), rather than issuing TDMD alone. Audio tray shows amber limitation when effects are enabled because only PC speaker output is implemented. Audio report explains the indicator. No PCM driver added. No compile or VM test performed.
