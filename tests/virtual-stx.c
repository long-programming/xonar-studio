// Test-only ALSA device for verify-hardware-settings.py. Xonar Studio links to
// the real libasound. This adapter replaces the hardware open in a private /dev.
#include <alsa/asoundlib.h>
#include <alsa/control_external.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <unistd.h>

struct element {
    const char *name;
    snd_ctl_elem_type_t type;
    unsigned channels;
};
#define SWITCH(name) {name, SND_CTL_ELEM_TYPE_BOOLEAN, 1}
static const struct element elems[] = {
    {"DAC Filter Playback Enum", SND_CTL_ELEM_TYPE_ENUMERATED, 1},
    SWITCH("De-emphasis Playback Switch"),
    {"Mic Source Capture Enum", SND_CTL_ELEM_TYPE_ENUMERATED, 1},
    SWITCH("Mic Capture Switch"),
    {"Mic Capture Volume", SND_CTL_ELEM_TYPE_INTEGER, 1},
    SWITCH("Mic Boost (+20dB)"),
    SWITCH("Line Capture Switch"),
    SWITCH("Aux Capture Switch"),
    {"Aux Capture Volume", SND_CTL_ELEM_TYPE_INTEGER, 2},
    SWITCH("IEC958 Validity Check Capture Switch"),
    {"Analog Output", SND_CTL_ELEM_TYPE_ENUMERATED, 1},
    {"Headphones Impedance Playback Enum", SND_CTL_ELEM_TYPE_ENUMERATED, 1},
};
#define COUNT (sizeof(elems) / sizeof(elems[0]))
struct card {
    snd_ctl_ext_t ext;
    int fd;
    int writable;
    int locked;
};
static struct card *writer;
static int fault(const char *name) {
    const char *mode = getenv("XONAR_TEST_FAULT");
    return mode && strcmp(name, mode) == 0;
}
static int count(snd_ctl_ext_t *ext) {
    return COUNT;
}
static int list(snd_ctl_ext_t *ext, unsigned n, snd_ctl_elem_id_t *id) {
    if (n >= COUNT)
        return -ENOENT;
    snd_ctl_elem_id_set_interface(id, SND_CTL_ELEM_IFACE_MIXER);
    snd_ctl_elem_id_set_name(id, elems[n].name);
    return 0;
}
static snd_ctl_ext_key_t find(snd_ctl_ext_t *ext, const snd_ctl_elem_id_t *id) {
    unsigned n = snd_ctl_elem_id_get_numid(id);
    if (n && n <= COUNT)
        return n - 1;
    for (n = 0; n < COUNT; ++n)
        if (!strcmp(elems[n].name, snd_ctl_elem_id_get_name(id)))
            return n;
    return SND_CTL_EXT_KEY_NOT_FOUND;
}
static int attributes(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, int *type, unsigned *access,
                      unsigned *channels) {
    *type = elems[k].type;
    *access = SND_CTL_EXT_ACCESS_READWRITE;
    if (fault("read-only"))
        *access = SND_CTL_EXT_ACCESS_READ;
    if (fault("inactive"))
        *access |= SND_CTL_EXT_ACCESS_INACTIVE;
    if (*type == SND_CTL_ELEM_TYPE_INTEGER)
        *access |= SND_CTL_EXT_ACCESS_TLV_READ;
    *channels = elems[k].channels;
    return 0;
}
static int range(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, long *min, long *max, long *step) {
    *min = 0;
    *max = 31;
    *step = 0;
    return 0;
}
static int enums(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, unsigned *n) {
    *n = k == 10 ? 3 : k == 11 ? 4 : 2;
    return 0;
}
static int label(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, unsigned item, char *s, size_t n) {
    const char *filters[] = {"Sharp Roll-off", "Slow Roll-off"};
    const char *sources[] = {"Mic Jack", "Front Panel"};
    const char *outputs[] = {"Speakers", "Headphones", "FP Headphones"};
    const char *bands[] = {"< 32 ohms", "32-64 ohms", "64-300 ohms", "300-600 ohms"};
    unsigned count;
    enums(ext, k, &count);
    if (item >= count)
        return -EINVAL;
    snprintf(s, n, "%s", (k == 10 ? outputs : k == 11 ? bands : k == 0 ? filters : sources)[item]);
    return 0;
}
static int read_values(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, long *v) {
    struct card *card = ext->private_data;
    unsigned char data[2];
    if (pread(card->fd, data, 2, 2 * k) != 2)
        return -EIO;
    for (unsigned i = 0; i < elems[k].channels; i++)
        v[i] = data[i];
    return 0;
}
static int read_enum(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, unsigned *v) {
    long n;
    int rc = read_values(ext, k, &n);
    if (rc == 0)
        *v = (unsigned)n;
    return rc;
}
static int write_values(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, long *v) {
    struct card *card = ext->private_data;
    if (!card->writable || !card->locked)
        return -EPERM;
    if (fault("write-failure"))
        return -EIO;
    if (fault("exit-before-write"))
        _exit(75);
    unsigned char data[2] = {0};
    for (unsigned i = 0; i < elems[k].channels; i++)
        data[i] = (unsigned char)v[i];
    if (fault("readback"))
        return 1;
    if (pwrite(card->fd, data, 2, 2 * k) != 2)
        return -EIO;
    // The driver's line input excludes mic and aux.
    if (v[0] && (k == 3 || k == 7 || k == 6)) {
        const unsigned char off = 0;
        if (k != 6) {
            if (pwrite(card->fd, &off, 1, 12) != 1)
                return -EIO;
        } else if (pwrite(card->fd, &off, 1, 6) != 1 || pwrite(card->fd, &off, 1, 14) != 1)
            return -EIO;
    }
    if (fault("exit-after-write"))
        _exit(75);
    return 1;
}
static int write_enum(snd_ctl_ext_t *ext, snd_ctl_ext_key_t k, unsigned *v) {
    long n = *v;
    return write_values(ext, k, &n);
}
static void release(snd_ctl_ext_t *ext) {
    struct card *card = ext->private_data;
    if (card == writer)
        writer = NULL;
    close(card->fd);
    free(card);
}
static const snd_ctl_ext_callback_t callbacks = {
    .close = release,
    .elem_count = count,
    .elem_list = list,
    .find_elem = find,
    .get_attribute = attributes,
    .get_integer_info = range,
    .get_enumerated_info = enums,
    .get_enumerated_name = label,
    .read_integer = read_values,
    .write_integer = write_values,
    .read_enumerated = read_enum,
    .write_enumerated = write_enum,
};
int snd_ctl_hw_open(snd_ctl_t **ctl, const char *name, int index, int mode) {
    if (access("/mnt/reader-unavailable", F_OK) == 0)
        return -EAGAIN;
    if (index != 23)
        return -ENODEV;
    struct card *card = calloc(1, sizeof(*card));
    if (!card)
        return -ENOMEM;
    card->writable = !(mode & SND_CTL_READONLY);
    card->fd = open("/mnt/state", card->writable ? O_RDWR : O_RDONLY);
    if (card->fd < 0) {
        int rc = -errno;
        free(card);
        return rc;
    }
    snd_ctl_ext_t *ext = &card->ext;
    ext->version = SND_CTL_EXT_VERSION;
    ext->card_idx = index;
    strcpy(ext->id, "STX");
    strcpy(ext->driver, fault("wrong-driver") ? "HDA" : "AV200");
    strcpy(ext->name, "Virtual STX");
    ext->poll_fd = -1;
    ext->callback = &callbacks;
    ext->private_data = card;
    static const unsigned tlv[] = {SND_CTL_TLVT_DB_SCALE, 8, (unsigned)-3450, 150};
    ext->tlv.p = tlv;
    int rc = snd_ctl_ext_create(ext, name, mode);
    if (rc < 0) {
        release(ext);
        return rc;
    }
    if (card->writable)
        writer = card;
    *ctl = ext->handle;
    return 0;
}
// External ALSA plugins have no lock callback. File locks model the kernel
// lock lifetime, including contention and automatic release on process death.
int snd_ctl_elem_lock(snd_ctl_t *ctl, snd_ctl_elem_id_t *id) {
    if (!writer || writer->ext.handle != ctl || fault("locked"))
        return -EBUSY;
    if (flock(writer->fd, LOCK_EX | LOCK_NB) < 0)
        return -errno;
    if (!strcmp(snd_ctl_elem_id_get_name(id), "Headphones Impedance Playback Enum") &&
        unlink("/mnt/start-playback-on-gain-lock") == 0) {
        FILE *stream = fopen("/mnt/asound/card23/pcm0p/sub0/hw_params", "w");
        if (!stream)
            return -EIO;
        int wrote = fputs("rate: 48000\n", stream);
        if (fclose(stream) != 0 || wrote == EOF)
            return -EIO;
    }
    writer->locked = 1;
    return 0;
}
