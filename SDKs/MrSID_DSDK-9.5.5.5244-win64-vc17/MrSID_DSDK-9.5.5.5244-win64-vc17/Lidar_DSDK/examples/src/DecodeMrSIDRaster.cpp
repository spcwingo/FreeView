// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */


// This demonstrates how to differentiate between MrSID Raster files and those containing LiDAR data

#include "main.h"
#include "support.h"
#include "lidar/Version.h"

LT_USE_LIDAR_NAMESPACE

void
DecodeMrSIDRaster()
{
   int gen = 0;
   bool raster = false;

   // call this to determine whether a MrSID file is a raster file or contains LiDAR data
   bool isMrSIDImage = Version::getMrSIDFileVersion(INPUT_PATH("meg_cr20.sid"), gen, raster);

   ASSERT(isMrSIDImage);
   ASSERT(raster == true);   
   ASSERT(gen == 3);
}
