#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <inttypes.h>
#include <signal.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/io.h>

/* ASUS Xonar DX: CMI8788 GPI0 reads auxiliary (FDD) power presence.
 * Source: Linux snd_virtuoso driver, oxygen_regs.h / xonar_cs43xx.c.
 * This utility READS ONE I/O REGISTER. It never writes to the device.
 */
#define PCI_RESOURCE "/sys/bus/pci/devices/0000:02:04.0/resource"
#define GPI_DATA_OFFSET 0xA4UL
#define EXT_POWER_BIT  0x01u
#define IORESOURCE_IO  0x00000100ULL

static volatile sig_atomic_t stop = 0;
static void on_signal(int signo) { (void)signo; stop = 1; }

static double seconds_between(const struct timespec *a, const struct timespec *b)
{
    return (double)(a->tv_sec - b->tv_sec) + (double)(a->tv_nsec - b->tv_nsec) / 1e9;
}

static unsigned long get_port(void)
{
    FILE *f = fopen(PCI_RESOURCE, "r");
    if (!f) {
        fprintf(stderr, "Cannot open %s: %s\n", PCI_RESOURCE, strerror(errno));
        exit(1);
    }
    unsigned long long start, end, flags;
    if (fscanf(f, "%llx %llx %llx", &start, &end, &flags) != 3) {
        fprintf(stderr, "Cannot read first PCI BAR resource.\n");
        fclose(f);
        exit(1);
    }
    fclose(f);
    if (!(flags & IORESOURCE_IO) || start == 0 || start + GPI_DATA_OFFSET > end ||
        start + GPI_DATA_OFFSET > 0xFFFFULL) {
        fprintf(stderr, "Unexpected Xonar PCI I/O resource (start=%#llx, end=%#llx, flags=%#llx).\n",
                start, end, flags);
        exit(1);
    }
    return (unsigned long)start + GPI_DATA_OFFSET;
}

static long parse_long(const char *s, long min, long max, const char *name)
{
    char *tail;
    errno = 0;
    long n = strtol(s, &tail, 10);
    if (errno || !*s || *tail || n < min || n > max) {
        fprintf(stderr, "Invalid %s: %s (valid range: %ld..%ld)\n", name, s, min, max);
        exit(2);
    }
    return n;
}

int main(int argc, char **argv)
{
    if (argc > 1 && (!strcmp(argv[1], "-h") || !strcmp(argv[1], "--help"))) {
        printf("Usage: sudo %s [seconds=30] [poll_ms=10]\n", argv[0]);
        printf("Monitors the Xonar DX external FDD power-presence input, read-only.\n");
        return 0;
    }
    if (argc > 3) {
        fprintf(stderr, "Usage: sudo %s [seconds=30] [poll_ms=10]\n", argv[0]);
        return 2;
    }
    long duration = argc > 1 ? parse_long(argv[1], 1, 3600, "duration in seconds") : 30;
    long interval = argc > 2 ? parse_long(argv[2], 1, 1000, "poll interval in ms") : 10;
    unsigned long port = get_port();
    if (ioperm(port, 1, 1) != 0) {
        fprintf(stderr, "ioperm(%#lx) failed: %s. Run with sudo; kernel lockdown may prevent raw I/O.\n",
                port, strerror(errno));
        return 1;
    }
    struct sigaction sa = {.sa_handler = on_signal};
    sigemptyset(&sa.sa_mask);
    sigaction(SIGINT, &sa, NULL);
    sigaction(SIGTERM, &sa, NULL);
    struct timespec initial, now;
    clock_gettime(CLOCK_MONOTONIC, &initial);
    unsigned char raw = inb(port);
    bool present = !!(raw & EXT_POWER_BIT);
    unsigned long samples = 0, absent_samples = present ? 0 : 1, transitions = 0;
    printf("ASUS Xonar DX auxiliary-power monitor (read only)\n");
    printf("PCI 0000:02:04.0, I/O port %#lx, GPI0: %s (raw=%#04x)\n",
           port, present ? "PRESENT" : "ABSENT", raw);
    printf("Sampling for %ld seconds every %ld ms. Press Ctrl-C to stop.\n", duration, interval);
    fflush(stdout);
    struct timespec pause = { .tv_sec = interval / 1000, .tv_nsec = (interval % 1000) * 1000000L };
    while (!stop) {
        clock_gettime(CLOCK_MONOTONIC, &now);
        if (seconds_between(&now, &initial) >= duration) break;
        unsigned char val = inb(port);
        bool next = !!(val & EXT_POWER_BIT);
        samples++;
        if (!next) absent_samples++;
        if (next != present) {
            transitions++;
            printf("%8.3f s: Power %s (raw=%#04x)\n", seconds_between(&now, &initial),
                   next ? "RESTORED" : "LOST", val);
            fflush(stdout);
            present = next;
        }
        nanosleep(&pause, NULL);
    }
    printf("Summary: %lu samples; %lu absent; %lu transitions; final=%s\n",
           samples, absent_samples, transitions, present ? "PRESENT" : "ABSENT");
    if (absent_samples || !present)
        puts("WARNING: At least one sample indicated missing external power.");
    else
        puts("Power-detect signal was present throughout sampling; this does NOT measure voltage quality.");
    ioperm(port, 1, 0);
    return (absent_samples || !present) ? 3 : 0;
}
