// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#ifndef __GEO_TIFF_UTILS_H__
#define __GEO_TIFF_UTILS_H__

#include "lidar/Metadata.h"
#include <stdio.h>

LT_BEGIN_LIDAR_NAMESPACE

namespace GeoTIFFUtils
{
   void dumpKeys(FILE *file, const Metadata &metadata);
}

LT_END_LIDAR_NAMESPACE

#endif // __GEO_TIFF_UTILS_H__
