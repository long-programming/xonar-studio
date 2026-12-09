#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <assert.h>
#include <errno.h>
typedef uint16_t u16;
#define GPIO_ST_HP 0x0080
#define GPIO_ST_HP_REAR 0x0002
#define GPIO_ST_OUTPUT_ENABLE 0x0001
#define OXYGEN_GPIO_DATA 0xa6
#define min(a,b) ((a)<(b)?(a):(b))
#define READ_ONCE(x) (x)
static void fake_guard(int *p) { (void)p; }
#define guard(x) fake_guard
#define module_param(...)
#define MODULE_PARM_DESC(...)
struct pci_dev {unsigned short subsystem_vendor, subsystem_device;};
struct xonar_pcm179x {bool hp_active;};
struct oxygen {struct pci_dev *pci; struct xonar_pcm179x *model_data; int mutex;};
struct snd_kcontrol {struct oxygen *private_data;};
struct snd_ctl_elem_value {struct {struct {unsigned int item[1];} enumerated;} value;};
static bool stx_relay_antipop=true;
static unsigned int stx_antipop_pre_ms=300,stx_antipop_post_ms=300;
static uint16_t fake_gpio;
static char logbuf[128];
static int n;
static int sleeps[2],nsleeps;
static int erroneous_route;
static int expect_gated;
static int original;
static void event(char c) {assert(n < 120);logbuf[n++]=c;logbuf[n]='\0';}
static u16 oxygen_read16(struct oxygen *chip,unsigned int off) {
 (void)chip; assert(off==0xa6);return fake_gpio;
}
static void oxygen_write16_masked(struct oxygen *chip,unsigned int off,u16 value,u16 mask) {
 (void)chip; assert(off==0xa6);assert(mask == (0x80|0x02));
 if(expect_gated && (fake_gpio & 1))erroneous_route=1;
 fake_gpio=(fake_gpio&~mask)|(value&mask);event('R');
}
static void oxygen_set_bits16(struct oxygen *chip,unsigned int off,u16 mask){
 (void)chip;assert(off==0xa6 && mask==1);fake_gpio|=mask;event('E');
}
static void xonar_disable_output(struct oxygen *chip){
 (void)chip;assert(fake_gpio&1);fake_gpio&=~1;event('D');
}
static void msleep(unsigned int ms){ assert(nsleeps<2);sleeps[nsleeps++]=ms;event('W');}
static void update_pcm1796_volume(struct oxygen *chip){
 assert(chip->model_data->hp_active == !!(fake_gpio&0x80));event('V');
}
static int st_output_switch_put(struct snd_kcontrol *ctl,
				struct snd_ctl_elem_value *value)
{
	struct oxygen *chip = ctl->private_data;
	struct xonar_pcm179x *data = chip->model_data;
	bool gate_output;
	u16 gpio_old, gpio;

	if (value->value.enumerated.item[0] > 2)
		return -EINVAL;

	guard(mutex)(&chip->mutex);
	gpio_old = oxygen_read16(chip, OXYGEN_GPIO_DATA);
	gpio = gpio_old;
	switch (value->value.enumerated.item[0]) {
	case 0:
		gpio &= ~(GPIO_ST_HP | GPIO_ST_HP_REAR);
		break;
	case 1:
		gpio |= GPIO_ST_HP | GPIO_ST_HP_REAR;
		break;
	case 2:
		gpio = (gpio | GPIO_ST_HP) & ~GPIO_ST_HP_REAR;
		break;
	}
	if (gpio == gpio_old)
		return 0;

	/* Protect only original-STX speaker <-> HP transitions.  In
	 * particular, don't touch GPIO 0 if analog output was disabled.
	 */
	gate_output = READ_ONCE(stx_relay_antipop) &&
		      chip->pci->subsystem_vendor == 0x1043 &&
		      chip->pci->subsystem_device == 0x835c &&
		      (gpio_old & GPIO_ST_OUTPUT_ENABLE) &&
		      ((gpio_old ^ gpio) & GPIO_ST_HP);
	if (gate_output) {
		unsigned int delay = min(READ_ONCE(stx_antipop_pre_ms), 2000U);

		xonar_disable_output(chip);
		if (delay)
			msleep(delay);
	}
	/* Masked routing preserves GPIO 0 and all unrelated GPIO state. */
	oxygen_write16_masked(chip, OXYGEN_GPIO_DATA, gpio,
			      GPIO_ST_HP | GPIO_ST_HP_REAR);
	data->hp_active = gpio & GPIO_ST_HP;
	update_pcm1796_volume(chip);
	if (gate_output) {
		unsigned int delay = min(READ_ONCE(stx_antipop_post_ms), 2000U);

		if (delay)
			msleep(delay);
		oxygen_set_bits16(chip, OXYGEN_GPIO_DATA,
				  GPIO_ST_OUTPUT_ENABLE);
	}
	return 1;
}

static int encode(int k){return k==0?0:k==1?0x82:0x80;}
static int run(int a,int b,int enabled,int origstx,int feature){
 struct pci_dev pci={0x1043,origstx?0x835c:0x85f4};
 struct xonar_pcm179x data={0};
 struct oxygen chip={&pci,&data,0};
 struct snd_kcontrol ctl={&chip};
 struct snd_ctl_elem_value v={0};
 const int xextra=0x0140; /* unrelated bits must remain unchanged */
 stx_relay_antipop=feature;
 stx_antipop_pre_ms=300;stx_antipop_post_ms=300;
 v.value.enumerated.item[0]=b;
 fake_gpio=xextra|encode(a)|enabled;
 original=fake_gpio;n=0;nsleeps=0;erroneous_route=0;logbuf[0]=0;
 expect_gated=(feature && origstx && enabled && ((a==0)!=(b==0)));
 int rc=st_output_switch_put(&ctl,&v);
 int target=xextra|encode(b)|enabled;
 assert(fake_gpio==target);
 assert(!erroneous_route);
 assert(rc==(a!=b));
 const char *expected=a==b?"":expect_gated?"DWRVWE":"RV";
 if(strcmp(expected,logbuf)){
    fprintf(stderr,"FAIL %d->%d enabled=%d stx=%d feature=%d: %s != %s\n",a,b,enabled,origstx,feature,logbuf,expected);exit(1);
 }
 if(expect_gated)assert(nsleeps==2&&sleeps[0]==300&&sleeps[1]==300);
 else assert(nsleeps==0);
 return 1;
}
int main(void){
 int tests=0;
 for(int a=0;a<3;a++)for(int b=0;b<3;b++)
  for(int en=0;en<2;en++)for(int stx=0;stx<2;stx++)for(int opt=0;opt<2;opt++)
   tests+=run(a,b,en,stx,opt);
 {struct pci_dev pci={0x1043,0x835c};struct xonar_pcm179x data={0};
  struct oxygen chip={&pci,&data,0};struct snd_kcontrol ctl={&chip};
  struct snd_ctl_elem_value v={0};v.value.enumerated.item[0]=3;
  fake_gpio=1;n=0;nsleeps=0;logbuf[0]=0;
  assert(st_output_switch_put(&ctl,&v)==-EINVAL);assert(fake_gpio==1&&n==0);
  tests++;
 }
 { struct pci_dev pci={0x1043,0x835c};struct xonar_pcm179x data={0};
  struct oxygen chip={&pci,&data,0};struct snd_kcontrol ctl={&chip};
  struct snd_ctl_elem_value v={0};v.value.enumerated.item[0]=1;
  fake_gpio=1;n=0;nsleeps=0;logbuf[0]=0;
  stx_antipop_pre_ms=5000;stx_antipop_post_ms=5001;
  assert(st_output_switch_put(&ctl,&v)==1);
  assert(sleeps[0]==2000 && sleeps[1]==2000);tests++;
 }
 {struct pci_dev pci={0xffff,0x835c};struct xonar_pcm179x data={0};
  struct oxygen chip={&pci,&data,0};struct snd_kcontrol ctl={&chip};
  struct snd_ctl_elem_value v={0};v.value.enumerated.item[0]=1;
  fake_gpio=1;n=0;nsleeps=0;logbuf[0]=0;expect_gated=0;
  assert(st_output_switch_put(&ctl,&v)==1);
  assert(strcmp(logbuf,"RV")==0);tests++;
 }
 {struct pci_dev pci={0x1043,0x835c};struct xonar_pcm179x data={0};
  struct oxygen chip={&pci,&data,0};struct snd_kcontrol ctl={&chip};
  struct snd_ctl_elem_value v={0};v.value.enumerated.item[0]=1;
  fake_gpio=1;n=0;nsleeps=0;logbuf[0]=0;expect_gated=1;
  stx_antipop_pre_ms=0;stx_antipop_post_ms=0;
  assert(st_output_switch_put(&ctl,&v)==1);
  assert(strcmp(logbuf,"DRVE")==0 && nsleeps==0);tests++;
 }
 printf("PASS: %d transition/state invariants (no physical audio test)\n",tests);
}
