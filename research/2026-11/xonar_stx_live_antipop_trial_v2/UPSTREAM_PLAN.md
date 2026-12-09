# Upstream Linux/ALSA submission plan

## What to establish before requesting review

1. Capture `uname -r`, `cat /proc/asound/cards`, and `lspci -nnk -d 13f6:8788` from the Kubuntu 26.04 workstation. Identify the distro source tree and its exact patched driver version.
2. Compile the source patch against the matching kernel and ensure successful module loading; preserve the distro's original module, Secure Boot signing and fallback kernel.
3. With the AV40's analog gain **initially at minimum**, compare the unmodified route behavior and the opt-in patch on all six directed output changes:
   - Speakers ↔ Rear Headphones
   - Speakers ↔ Front Headphones
   - Rear Headphones ↔ Front Headphones
4. Inspect whether GPIO gating alone helps, and measure for transient peaks through the RCA output with a suitably isolated audio measurement interface if available. Do not connect high-level outputs to microphone inputs without appropriate attenuation/isolation.
5. Determine minimum reliable pre/post delays (try 0, 50, 100, 200, 300, 800 ms), protecting speakers and headphones, while keeping digital playback paused. Confirm repeatability through suspend/resume and repeated transitions.
6. Check baseline functionality: independent KDE volume memories; line-out, front and rear headphone outputs; front-panel microphone; headphone gain; software mute; power-off and reboot; no regression to other Xonar cards.
7. If successful, shrink this research prototype: replace ad-hoc runtime module parameters with the preferred narrowly scoped quirk/timing interface after feedback from ALSA maintainers; keep existing default behavior on other models.
8. Submit a properly signed-off original Linux patch via `git format-patch`/`git send-email`, to the recipients returned by `scripts/get_maintainer.pl sound/pci/oxygen/xonar_pcm179x.c`, including `linux-sound@vger.kernel.org`. Provide before/after recording or test measurements plus hardware identifier, not merely a speculative Windows analogy.

### Build/rollout risk

This is an internal kernel module change. Installing into Kubuntu is **not equivalent** to installing an application or a PipeWire plugin. A kernel update can replace the modified module. Strong candidate for an ALSA upstream fix, but do not set opt-in default on all machines before physical validation.

### Suggested commit message after successful physical test

```
ALSA: oxygen: xonar: suppress STX analog relay transients on route changes

On the original Xonar Essence STX (subsystem 1043:835c), switching
between rear speakers and either headphone connector can produce an
audible analog transient even when the PCM stream is paused or muted.

Disable analog output on GPIO 0 while changing the speaker/headphone
routing GPIO bits, wait for analog settling, then restore the prior
enabled state. Keep rear/front headphone switches unchanged and scope
the mitigation to the affected STX subsystem.

Tested-by: [insert actual tester/address after successful verification]
Signed-off-by: [actual contributor name and verified email]
```

Do not send this commit as a tested fix until the hardware measurements and distro compilation have been performed. Follow current kernel contribution instructions for mailing lists, coding style and declarations.
