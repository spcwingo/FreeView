// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#include "lt_base.h"


LT_STATUS DecodeJP2ToBBB(void);
LT_STATUS DecodeJP2ToJPG(void);
LT_STATUS DecodeJP2ToMemory(void);

LT_STATUS DecodeMrSIDBandSelection(void);
LT_STATUS DecodeMrSIDToMemory(void);
LT_STATUS DecodeMrSIDLidar(void);
LT_STATUS DecodeMrSIDToRaw(void);
LT_STATUS DecodeMrSIDToTIFF(void);

LT_STATUS DecodeNITFToBBB(void);

LT_STATUS DerivedImageFilter(void);
LT_STATUS DerivedImageReader(void);
LT_STATUS DerivedImageWriter(void);
LT_STATUS DerivedStream(void);

LT_STATUS ErrorHandling(void);
LT_STATUS GeoScene(void);
LT_STATUS ImageInfo(void);
LT_STATUS InterruptDelegate(void);
LT_STATUS MetadataDump(void);
LT_STATUS Pipeline(void);
LT_STATUS ProgressDelegate(void);
LT_STATUS SceneBuffer(void);
LT_STATUS Mosaic(void);
LT_STATUS UserTest(void);

#ifdef __cplusplus
extern "C" {
#endif

LT_STATUS UsingCInterface(void);
LT_STATUS UsingCStream(void);

#ifdef __cplusplus
}
#endif

LT_STATUS UsingStreams(void);
