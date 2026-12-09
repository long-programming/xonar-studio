#!/usr/bin/env bash
# Never executes downloaded Windows installers; downloads only.
set -euo pipefail
mkdir -p drivers
# ASUS original 8.1.8.1823: use ASUS's official support page to download the ZIP
# (its dynamic download button has no independently verified static URL).
printf '%s\n' 'ASUS 8.1.8.1823: https://www.asus.com/us/supportonly/xonar_essence_stx/helpdesk_download/'
printf '%s\n' 'Save STX_8_1_8_1823_Win10.zip to drivers/ using your browser.'
# Primary UNi 1823 download currently responds 404; Google Drive mirror from UNi site:
printf '%s\n' 'UNi 1.80a r3 mirror (officially linked): https://drive.google.com/uc?id=0B_LiLEPf2Ii3VDAtQjh4WVJVeVU'
printf '%s\n' 'If necessary use https://uni.maxedtech.com/download/uni-xonar-1823-v1-80a-r3/ to download to drivers/.'
# UNi 1.81a r2 direct official publisher link (valid source).
curl -fL --retry 2 -o drivers/UNi-Xonar-W10-1825-v1.81a-r2.exe 'https://maxedtech.com/wp-content/uploads/2017/01/UNi-Xonar-W10-1825-v1.81a-r2.exe' || \
  printf '%s\n' 'Download failed: use https://uni.maxedtech.com/download/uni-xonar-w10-1825-v1-81a-r2/ in a browser.'
