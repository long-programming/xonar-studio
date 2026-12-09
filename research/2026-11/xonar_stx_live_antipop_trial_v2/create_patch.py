#!/usr/bin/env python3
"""Generate an EXPERIMENTAL patch from verified upstream source fragments.

Source: torvalds/linux sound/pci/oxygen/xonar_pcm179x.c, blob
837a9505382a2f53c923a91a4197aa3cfe95ffa0 (27 Nov 2026).
This script does not modify the user's running kernel.
"""
from pathlib import Path
import difflib, re

out = Path(__file__).resolve().parent
path='sound/pci/oxygen/xonar_pcm179x.c'

old_includes = '''#include <linux/pci.h>
#include <linux/delay.h>
#include <linux/mutex.h>
#include <sound/ac97_codec.h>
#include <sound/control.h>
#include <sound/core.h>
#include <sound/info.h>
'''
new_includes = '''#include <linux/pci.h>
#include <linux/delay.h>
#include <linux/mutex.h>
#include <linux/minmax.h>
#include <linux/moduleparam.h>
#include <sound/ac97_codec.h>
#include <sound/control.h>
#include <sound/core.h>
#include <sound/info.h>
'''
old_defs = '''#define GPIO_DB_MASK\t\t0x0030
#define GPIO_DB_H6\t\t0x0000

#define GPIO_ST_OUTPUT_ENABLE\t0x0001
#define GPIO_ST_HP_REAR\t\t0x0002
#define GPIO_ST_MAGIC\t\t0x0040
#define GPIO_ST_HP\t\t0x0080

#define GPIO_XENSE_OUTPUT_ENABLE\t(0x0001 | 0x0010 | 0x0020)
#define GPIO_XENSE_SPEAKERS\t\t0x0080

#define I2C_DEVICE_PCM1796(i)\t(0x98 + ((i) << 1))\t/* 10011, ii, /W=0 */
#define I2C_DEVICE_CS2000\t0x9c\t\t\t/* 100111, 0, /W=0 */
'''
new_defs = old_defs.replace(
    "#define GPIO_XENSE_OUTPUT_ENABLE",
    """/* Experimental: disabled until this hardware has been tested. */
static bool stx_relay_antipop;
module_param(stx_relay_antipop, bool, 0644);
MODULE_PARM_DESC(stx_relay_antipop,
		"Gate analog output during STX speaker/headphone switches");

static unsigned int stx_antipop_pre_ms = 300;
module_param(stx_antipop_pre_ms, uint, 0644);
MODULE_PARM_DESC(stx_antipop_pre_ms, "STX output-off settling time (ms, max 2000)");

static unsigned int stx_antipop_post_ms = 300;
module_param(stx_antipop_post_ms, uint, 0644);
MODULE_PARM_DESC(stx_antipop_post_ms, "STX relay settling time (ms, max 2000)");

#define GPIO_XENSE_OUTPUT_ENABLE""")
old_fun = '''static int st_output_switch_put(struct snd_kcontrol *ctl,
\t\t\t\tstruct snd_ctl_elem_value *value)
{
\tstruct oxygen *chip = ctl->private_data;
\tstruct xonar_pcm179x *data = chip->model_data;
\tu16 gpio_old, gpio;

\tguard(mutex)(&chip->mutex);
\tgpio_old = oxygen_read16(chip, OXYGEN_GPIO_DATA);
\tgpio = gpio_old;
\tswitch (value->value.enumerated.item[0]) {
\tcase 0:
\t\tgpio &= ~(GPIO_ST_HP | GPIO_ST_HP_REAR);
\t\tbreak;
\tcase 1:
\t\tgpio |= GPIO_ST_HP | GPIO_ST_HP_REAR;
\t\tbreak;
\tcase 2:
\t\tgpio = (gpio | GPIO_ST_HP) & ~GPIO_ST_HP_REAR;
\t\tbreak;
\t}
\toxygen_write16(chip, OXYGEN_GPIO_DATA, gpio);
\tdata->hp_active = gpio & GPIO_ST_HP;
\tupdate_pcm1796_volume(chip);
\treturn gpio != gpio_old;
}
'''
new_fun = '''static int st_output_switch_put(struct snd_kcontrol *ctl,
\t\t\t\tstruct snd_ctl_elem_value *value)
{
\tstruct oxygen *chip = ctl->private_data;
\tstruct xonar_pcm179x *data = chip->model_data;
\tbool gate_output;
\tu16 gpio_old, gpio;

\tif (value->value.enumerated.item[0] > 2)
\t\treturn -EINVAL;

\tguard(mutex)(&chip->mutex);
\tgpio_old = oxygen_read16(chip, OXYGEN_GPIO_DATA);
\tgpio = gpio_old;
\tswitch (value->value.enumerated.item[0]) {
\tcase 0:
\t\tgpio &= ~(GPIO_ST_HP | GPIO_ST_HP_REAR);
\t\tbreak;
\tcase 1:
\t\tgpio |= GPIO_ST_HP | GPIO_ST_HP_REAR;
\t\tbreak;
\tcase 2:
\t\tgpio = (gpio | GPIO_ST_HP) & ~GPIO_ST_HP_REAR;
\t\tbreak;
\t}
\tif (gpio == gpio_old)
\t\treturn 0;

\t/* Protect only original-STX speaker <-> HP transitions.  In
\t * particular, don't touch GPIO 0 if analog output was disabled.
\t */
\tgate_output = READ_ONCE(stx_relay_antipop) &&
\t\t      chip->pci->subsystem_vendor == 0x1043 &&\n\t\t      chip->pci->subsystem_device == 0x835c &&
\t\t      (gpio_old & GPIO_ST_OUTPUT_ENABLE) &&
\t\t      ((gpio_old ^ gpio) & GPIO_ST_HP);
\tif (gate_output) {
\t\tunsigned int delay = min(READ_ONCE(stx_antipop_pre_ms), 2000U);

\t\txonar_disable_output(chip);
\t\tif (delay)
\t\t\tmsleep(delay);
\t}
\t/* Masked routing preserves GPIO 0 and all unrelated GPIO state. */
\toxygen_write16_masked(chip, OXYGEN_GPIO_DATA, gpio,
\t\t\t      GPIO_ST_HP | GPIO_ST_HP_REAR);
\tdata->hp_active = gpio & GPIO_ST_HP;
\tupdate_pcm1796_volume(chip);
\tif (gate_output) {
\t\tunsigned int delay = min(READ_ONCE(stx_antipop_post_ms), 2000U);

\t\tif (delay)
\t\t\tmsleep(delay);
\t\toxygen_set_bits16(chip, OXYGEN_GPIO_DATA,
\t\t\t\t  GPIO_ST_OUTPUT_ENABLE);
\t}
\treturn 1;
}
'''

def hunk(before,after,old_start,new_start):
    diff=list(difflib.unified_diff(before.splitlines(True),after.splitlines(True),fromfile='a',tofile='b',n=10))
    body=[]
    for line in diff[2:]:
        if line.startswith('@@'):
            count_old=len(before.splitlines());count_new=len(after.splitlines())
            body.append(f'@@ -{old_start},{count_old} +{new_start},{count_new} @@\n')
        else: body.append(line)
    return ''.join(body)

# Verified source locations, match upstream GitHub blob above.
inc_start=174; def_start=200;fun_start=870
inc_len_diff=len(new_includes.splitlines())-len(old_includes.splitlines())
def_len_diff=len(new_defs.splitlines())-len(old_defs.splitlines())
# Full-fixture diff gives GNU patch balanced context around insertions.
# Actual upstream neighboring lines are included in the fragment above, so
# the fixture placeholder MUST NOT appear in the distributable patch.

def position_at(start, block, target):
    line = len(start.splitlines()) + 1
    assert line <= target, (line, target)
    return start + ('/* unrelated source fixture */\n' * (target - line)) + block

old_fixture = position_at('', old_includes, inc_start)
old_fixture = position_at(old_fixture, old_defs, def_start)
old_fixture = position_at(old_fixture, old_fun, fun_start)
new_fixture = position_at('', new_includes, inc_start)
new_fixture = position_at(new_fixture, new_defs, def_start + inc_len_diff)
new_fixture = position_at(new_fixture, new_fun, fun_start + inc_len_diff + def_len_diff)
(out/'fixture_before.c').write_text(old_fixture)
(out/'fixture_after.c').write_text(new_fixture)
patch = ''.join(difflib.unified_diff(old_fixture.splitlines(True),
                new_fixture.splitlines(True),fromfile='a/'+path,tofile='b/'+path,n=3))
(out/'0001-EXPERIMENTAL-xonar-stx-route-antipop.patch').write_text(patch)
assert 'unrelated source fixture' not in patch, 'Patch must not rely on synthetic context'
print('Generated', len(patch),'byte patch')
