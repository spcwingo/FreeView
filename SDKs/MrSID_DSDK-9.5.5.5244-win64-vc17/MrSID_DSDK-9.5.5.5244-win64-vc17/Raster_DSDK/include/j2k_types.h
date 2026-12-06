// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#ifndef J2K_TYPES_H
#define J2K_TYPES_H

// lt_lib_mrsid_core
#include "lti_types.h"

LT_BEGIN_LIZARDTECH_NAMESPACE

/**
 * constants used to define progression orders
 */
enum J2KProgressionOrder
{
   J2K_ORDER_INVALID = 0,
   J2K_ORDER_LRCP    = 1,
   J2K_ORDER_RLCP    = 2,
   J2K_ORDER_RPCL    = 3,
   J2K_ORDER_PCRL    = 4,
   J2K_ORDER_CPRL    = 5
};


/**
 * constants used to define tile part styles
 */
enum J2KTilePartFlags
{
   J2K_TILEPART_FLAG_NONE  = 0,				// internal only, do not use this setting yourself
   J2K_TILEPART_FLAG_R     = 1,
   J2K_TILEPART_FLAG_L     = 2,
   J2K_TILEPART_FLAG_C     = 4,
   J2K_TILEPART_FLAG_MAX   = (J2K_TILEPART_FLAG_R |   // internal only, do not use this setting yourself
                              J2K_TILEPART_FLAG_L |
                              J2K_TILEPART_FLAG_C)
};


/**
 * file format (roughly)
 */
enum J2KFileFormat
{
   J2K_FILEFORMAT_INVALID  = 0,
   J2K_FILEFORMAT_JPC      = 1,
   J2K_FILEFORMAT_JP2      = 2,
   J2K_FILEFORMAT_JPX      = 3
};


/**
 * profiles (Rsiz marker)
 */
enum J2KProfile
{
   J2K_PROFILE_DEFAULT,
   J2K_PROFILE_0,
   J2K_PROFILE_1,
   J2K_PROFILE_2,
   J2K_PROFILE_CINEMA2K,
   J2K_PROFILE_CINEMA4K,
   J2K_PROFILE_PART2
};


enum J2KErrorDisposition
{
   J2K_ERROR_DISPOSTION_IGNORE,
   J2K_ERROR_DISPOSTION_STDERR,
   J2K_ERROR_DISPOSTION_THROW
};


class JPCReader;

LT_END_LIZARDTECH_NAMESPACE

#endif // J2K_TYPES_H
